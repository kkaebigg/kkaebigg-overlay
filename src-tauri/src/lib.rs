
mod config;
mod geometry;
mod schedule;
mod shops;
mod tasklist;
mod updater;
mod version;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WindowEvent};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_updater::UpdaterExt;

use config::Settings;
use geometry::{Rect, Side};
use shops::Shops;
use tasklist::{ReplaceOutcome, TaskList};
use updater::UpdateStatus;

const REMOTE_URL: &str = "https://kkaebigg.com/static/homework.json";
const REMOTE_SHOPS_URL: &str = "https://kkaebigg.com/static/overlay-shops.json";
const DEFAULT_TASKS: &str = include_str!("../default_tasks.json");
const DEFAULT_SHOPS: &str = include_str!("../default_shops.json");
const FETCH_INTERVAL_SECS: u64 = 30 * 60;
const FETCH_TIMEOUT_SECS: u64 = 10;
const MAX_REMOTE_BYTES: usize = 256 * 1024;
const MAX_REMOTE_SHOPS_BYTES: usize = 1024 * 1024;
const TASKBAR_INSET: i32 = 48;
const MAIN: &str = "main";
const SHOP: &str = "shop";
const BOX: &str = "box";
const SETTINGS: &str = "settings";
const SETTINGS_W: f64 = 640.0;
const SETTINGS_H: f64 = 420.0;
const UPDATE_CHECK_SECS: u64 = 6 * 3600;
const UPDATE_MIN_GAP_SECS: u64 = 10 * 60;
const SHOP_W_LOGICAL: f64 = 320.0;
const SHOP_GAP_LOGICAL: f64 = 8.0;
const BOX_W_LOGICAL: f64 = 300.0;
const BOX_GAP_LOGICAL: f64 = 6.0;
const BOX_H_DEFAULT_LOGICAL: f64 = 160.0;
const BOX_GRACE_MS: u64 = 250;
const SAVE_INTERVAL_MS: u64 = 800;
const MIN_SIZE: (f64, f64) = (220.0, 320.0);
const TILE_SIZE: f64 = 64.0;
const TILE_MARGIN: f64 = 16.0;

struct AppState {
    settings: Mutex<Settings>,
    tasks: Mutex<TaskList>,
    shops: Mutex<Shops>,
    shop_view: Mutex<Option<ShopView>>,
    box_view: Mutex<Option<BoxView>>,
    box_hide_gen: AtomicU64,
    config_path: std::path::PathBuf,
    version: String,
    bounds_dirty: AtomicBool,
    collapsed: AtomicBool,
    update_status: Mutex<UpdateStatus>,
    changelog: Mutex<updater::Changelog>,
    updating: AtomicBool,
    last_check_ms: AtomicU64,
}

struct ShopView {
    shop_id: String,
    period: String,
}

#[derive(Serialize, Clone)]
struct ShopPayload {
    shop: shops::Shop,
    boxes: HashMap<String, shops::BoxDef>,
    period: String,
    opacity: f64,
    side: String,
}

struct BoxView {
    box_id: String,
    name: String,
    pinned: bool,
    target_h: f64,
}

#[derive(Serialize, Clone)]
struct BoxPayload {
    def: shops::BoxDef,
    name: String,
    pinned: bool,
    opacity: f64,
}

#[derive(Serialize, Clone)]
struct StatePayload {
    tasks: TaskList,
    checked: HashMap<String, bool>,
    visible: HashMap<String, bool>,
    opacity: f64,
    always_on_top: bool,
    autostart: bool,
    no_activate: bool,
    hotkey: String,
    shop_side: String,
    version: String,
    version_label: String,
    update_available: bool,
}

fn bundled_tasks() -> TaskList {
    tasklist::parse_and_validate(DEFAULT_TASKS).expect("번들 기본 목록은 항상 유효")
}

fn bundled_shops() -> Shops {
    shops::parse_and_validate(DEFAULT_SHOPS).expect("번들 기본 상점본은 항상 유효")
}

fn persist(state: &AppState) {
    let settings = state.settings.lock().unwrap();
    if let Err(e) = config::save(&state.config_path, &settings) {
        eprintln!("[overlay] 설정 저장 실패: {e}");
    }
}

fn snapshot(state: &AppState) -> StatePayload {
    let now = schedule::now_kst();
    let settings = state.settings.lock().unwrap();
    let tasks = state.tasks.lock().unwrap();
    let mut checked = HashMap::new();
    let mut visible = HashMap::new();
    for item in &tasks.items {
        let is_checked = settings
            .checks
            .get(&item.id)
            .map(|ts| schedule::check_valid(now, &item.period, &tasks.reset, *ts))
            .unwrap_or(false);
        checked.insert(item.id.clone(), is_checked);
        let vis = settings
            .visibility
            .get(&item.id)
            .copied()
            .unwrap_or(!item.default_hidden);
        visible.insert(item.id.clone(), vis);
    }
    StatePayload {
        tasks: tasks.clone(),
        checked,
        visible,
        opacity: settings.opacity,
        always_on_top: settings.always_on_top,
        autostart: settings.autostart,
        no_activate: settings.no_activate,
        hotkey: settings.hotkey.clone(),
        shop_side: settings.shop_side.clone(),
        version: state.version.clone(),
        version_label: version::version_label(&state.version),
        update_available: updater::update_available(&state.update_status.lock().unwrap()),
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn collapse_window(app: &AppHandle) {
    close_shop_window(app);
    let state = app.state::<AppState>();
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let Ok(Some(m)) = w.current_monitor().or_else(|_| w.primary_monitor()) else { return };
    if state.collapsed.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = app.emit("collapsed", true);
    let a = m.work_area();
    let work = Rect::new(a.position.x, a.position.y, a.size.width as i32, a.size.height as i32);
    let _ = w.set_resizable(false);
    let _ = w.set_min_size(None::<LogicalSize<f64>>);
    apply_bounds(&w, geometry::tile_rect(work, m.scale_factor(), TILE_SIZE, TILE_MARGIN));
    persist(&state);
}

fn expand_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(w) = app.get_webview_window(MAIN) else { return };
    if !state.collapsed.load(Ordering::SeqCst) {
        return;
    }
    let saved = state.settings.lock().unwrap().bounds;
    if let Some(saved) = saved {
        let (monitors, primary) = collect_monitors(&w);
        let bounds = geometry::correct_bounds(saved, &monitors, primary);
        apply_bounds(&w, bounds);
        state.settings.lock().unwrap().bounds = Some(bounds);
    }
    let _ = w.set_min_size(Some(LogicalSize::new(MIN_SIZE.0, MIN_SIZE.1)));
    let _ = w.set_resizable(true);
    state.collapsed.store(false, Ordering::SeqCst);
    let _ = app.emit("collapsed", false);
}

fn quit(app: &AppHandle) {
    persist(&app.state::<AppState>());
    app.exit(0);
}

fn show_window(app: &AppHandle) {
    expand_window(app);
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}

fn hide_window_handle(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.hide();
    }
    close_shop_window(app);
}

fn toggle_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let collapsed = app.state::<AppState>().collapsed.load(Ordering::SeqCst);
        if w.is_visible().unwrap_or(false) && !collapsed {
            let _ = w.hide();
            close_shop_window(app);
        } else {
            show_window(app);
        }
    }
}

#[cfg(windows)]
fn apply_no_activate(window: &tauri::WebviewWindow, on: bool) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, GWL_EXSTYLE, WS_EX_NOACTIVATE,
    };

    let handle = window.window_handle().map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(h) = handle.as_raw() else {
        return Err("Win32 핸들이 아님".into());
    };
    let hwnd = h.hwnd.get() as HWND;
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if on {
            ex |= WS_EX_NOACTIVATE as isize;
        } else {
            ex &= !(WS_EX_NOACTIVATE as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
    }
    Ok(())
}

#[cfg(not(windows))]
fn apply_no_activate(_window: &tauri::WebviewWindow, _on: bool) -> Result<(), String> {
    Ok(())
}

/// autostart 등록 이름은 productName 을 따르므로, 이름이 바뀌면 고아로 남는 옛 등록을 지운다.
#[cfg(windows)]
fn remove_legacy_autostart() {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    };
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Run\0"
        .encode_utf16()
        .collect();
    let legacy: Vec<u16> = "깨비지지 오늘 할 일\0".encode_utf16().collect();
    unsafe {
        let mut hkey: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey)
            == ERROR_SUCCESS
        {
            let _ = RegDeleteValueW(hkey, legacy.as_ptr());
            RegCloseKey(hkey);
        }
    }
}

#[cfg(not(windows))]
fn remove_legacy_autostart() {}

fn monitor_rect(m: &tauri::window::Monitor) -> Rect {
    let p = m.position();
    let s = m.size();
    Rect::new(p.x, p.y, s.width as i32, s.height as i32)
}

fn collect_monitors(w: &tauri::WebviewWindow) -> (Vec<Rect>, usize) {
    let monitors = w.available_monitors().unwrap_or_default();
    let rects: Vec<Rect> = monitors.iter().map(monitor_rect).collect();
    let primary = w
        .primary_monitor()
        .ok()
        .flatten()
        .map(|p| monitor_rect(&p))
        .and_then(|pr| rects.iter().position(|r| *r == pr))
        .unwrap_or(0);
    (rects, primary)
}

fn apply_bounds(w: &tauri::WebviewWindow, r: Rect) {
    let _ = w.set_position(PhysicalPosition { x: r.x, y: r.y });
    let _ = w.set_size(PhysicalSize {
        width: r.w.max(1) as u32,
        height: r.h.max(1) as u32,
    });
}

fn work_area_rect(m: &tauri::window::Monitor) -> Rect {
    let a = m.work_area();
    Rect::new(a.position.x, a.position.y, a.size.width as i32, a.size.height as i32)
}

fn collect_work_areas(w: &tauri::WebviewWindow) -> (Vec<Rect>, usize) {
    let monitors = w.available_monitors().unwrap_or_default();
    let rects: Vec<Rect> = monitors.iter().map(work_area_rect).collect();
    let primary = w
        .primary_monitor()
        .ok()
        .flatten()
        .map(|p| work_area_rect(&p))
        .and_then(|pr| rects.iter().position(|r| *r == pr))
        .unwrap_or(0);
    (rects, primary)
}

fn shop_side(state: &AppState) -> Side {
    if state.settings.lock().unwrap().shop_side == "right" {
        Side::Right
    } else {
        Side::Left
    }
}

fn position_shop_window(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN) else { return };
    let Some(shop) = app.get_webview_window(SHOP) else { return };
    let (Ok(pos), Ok(size)) = (main.outer_position(), main.outer_size()) else { return };
    let main_rect = Rect::new(pos.x, pos.y, size.width as i32, size.height as i32);
    let scale = main
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let shop_w = (SHOP_W_LOGICAL * scale).round() as i32;
    let gap = (SHOP_GAP_LOGICAL * scale).round() as i32;
    let (areas, primary) = collect_work_areas(&main);
    let side = shop_side(&app.state::<AppState>());
    let r = geometry::shop_bounds(main_rect, &areas, primary, side, shop_w, gap);
    apply_bounds(&shop, r);
}

fn show_shop_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(shop) = app.get_webview_window(SHOP) else { return };
    let (always, noact) = {
        let s = state.settings.lock().unwrap();
        (s.always_on_top, s.no_activate)
    };
    let _ = shop.set_always_on_top(always);
    if noact {
        if let Err(e) = apply_no_activate(&shop, true) {
            eprintln!("[overlay] 물품 창 NOACTIVATE 적용 실패: {e}");
        }
    }
    position_shop_window(app);
    let _ = shop.show();
    let _ = app.emit_to(SHOP, "shop-data", true);
}

fn emit_shop_view(app: &AppHandle) {
    let id = app
        .state::<AppState>()
        .shop_view
        .lock()
        .unwrap()
        .as_ref()
        .map(|v| v.shop_id.clone())
        .unwrap_or_default();
    let _ = app.emit_to(MAIN, "shop-view", id);
}

fn close_shop_window(app: &AppHandle) {
    if let Some(shop) = app.get_webview_window(SHOP) {
        let _ = shop.hide();
    }
    *app.state::<AppState>().shop_view.lock().unwrap() = None;
    close_box_window(app);
    emit_shop_view(app);
}

fn reposition_shop_if_open(app: &AppHandle) {
    if app.state::<AppState>().shop_view.lock().unwrap().is_some() {
        position_shop_window(app);
    }
    reposition_box_if_open(app);
}

fn position_box_window(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN) else { return };
    let Some(shop) = app.get_webview_window(SHOP) else { return };
    let Some(boxw) = app.get_webview_window(BOX) else { return };
    let (Ok(mp), Ok(ms)) = (main.outer_position(), main.outer_size()) else { return };
    let (Ok(sp), Ok(ss)) = (shop.outer_position(), shop.outer_size()) else { return };
    let main_rect = Rect::new(mp.x, mp.y, ms.width as i32, ms.height as i32);
    let shop_rect = Rect::new(sp.x, sp.y, ss.width as i32, ss.height as i32);
    let scale = shop
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let (box_w, gap, box_h) = {
        let state = app.state::<AppState>();
        let view = state.box_view.lock().unwrap();
        let Some(v) = view.as_ref() else { return };
        let box_w = (BOX_W_LOGICAL * scale).round() as i32;
        let gap = (BOX_GAP_LOGICAL * scale).round() as i32;
        let box_h = (v.target_h.max(40.0) * scale).round() as i32;
        (box_w, gap, box_h)
    };
    let (areas, primary) = collect_work_areas(&shop);
    let r = geometry::box_bounds(shop_rect, main_rect, &areas, primary, box_w, box_h, gap);
    apply_bounds(&boxw, r);
}

fn show_box_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Some(boxw) = app.get_webview_window(BOX) else { return };
    let always = state.settings.lock().unwrap().always_on_top;
    let _ = boxw.set_always_on_top(always);
    // 상자 창은 설정과 무관하게 항상 포커스를 가져가지 않는다.
    if let Err(e) = apply_no_activate(&boxw, true) {
        eprintln!("[overlay] 상자 창 NOACTIVATE 적용 실패: {e}");
    }
    position_box_window(app);
    let _ = boxw.show();
    let _ = app.emit_to(BOX, "box-data", true);
    let _ = app.emit_to(SHOP, "box-open", true);
}

fn close_box_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.box_hide_gen.fetch_add(1, Ordering::SeqCst);
    if let Some(boxw) = app.get_webview_window(BOX) {
        let _ = boxw.hide();
    }
    *state.box_view.lock().unwrap() = None;
    let _ = app.emit_to(SHOP, "box-open", false);
}

fn reposition_box_if_open(app: &AppHandle) {
    if app.state::<AppState>().box_view.lock().unwrap().is_some() {
        position_box_window(app);
    }
}

fn center_settings_window(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN) else { return };
    let Some(win) = app.get_webview_window(SETTINGS) else { return };
    let (areas, primary) = collect_work_areas(&main);
    let area = if let (Ok(pos), Ok(size)) = (main.outer_position(), main.outer_size()) {
        let mr = Rect::new(pos.x, pos.y, size.width as i32, size.height as i32);
        areas
            .iter()
            .copied()
            .filter(|a| {
                let ox = (a.x + a.w).min(mr.x + mr.w) - a.x.max(mr.x);
                let oy = (a.y + a.h).min(mr.y + mr.h) - a.y.max(mr.y);
                ox > 0 && oy > 0
            })
            .max_by_key(|a| {
                let ox = ((a.x + a.w).min(mr.x + mr.w) - a.x.max(mr.x)).max(0) as i64;
                let oy = ((a.y + a.h).min(mr.y + mr.h) - a.y.max(mr.y)).max(0) as i64;
                ox * oy
            })
            .or_else(|| areas.get(primary).copied())
    } else {
        areas.get(primary).copied()
    };
    let Some(area) = area else { return };
    let scale = main
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let w = (SETTINGS_W * scale).round() as i32;
    let h = (SETTINGS_H * scale).round() as i32;
    let x = area.x + ((area.w - w) / 2).max(0);
    let y = area.y + ((area.h - h) / 2).max(0);
    let _ = win.set_size(PhysicalSize { width: w.max(1) as u32, height: h.max(1) as u32 });
    let _ = win.set_position(PhysicalPosition { x, y });
}

// 설정 창은 글자 입력이 필요해 NOACTIVATE 를 적용하지 않는다.
fn show_settings_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window(SETTINGS) else { return };
    let always = app.state::<AppState>().settings.lock().unwrap().always_on_top;
    let _ = win.set_always_on_top(always);
    center_settings_window(app);
    let _ = win.show();
    let _ = win.unminimize();
    let _ = win.set_focus();
    let _ = app.emit_to(MAIN, "settings-visible", true);
    maybe_check_update(app, false);
}

fn hide_settings_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window(SETTINGS) {
        let _ = win.hide();
    }
    let _ = app.emit_to(MAIN, "settings-visible", false);
}

fn toggle_settings_window(app: &AppHandle) {
    let visible = app
        .get_webview_window(SETTINGS)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    if visible {
        hide_settings_window(app);
    } else {
        show_settings_window(app);
    }
}

fn set_update_status(app: &AppHandle, s: UpdateStatus) {
    let avail = updater::update_available(&s);
    *app.state::<AppState>().update_status.lock().unwrap() = s.clone();
    let _ = app.emit("update-status", &s);
    let _ = app.emit("update-available", avail);
}

enum LatestFetch {
    Ok(String),
    NotFound,
    Fail(String),
}

fn fetch_latest_raw() -> LatestFetch {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS))
        .user_agent(concat!("kkaebigg-overlay/", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(e) => return LatestFetch::Fail(e.to_string()),
    };
    let resp = match client.get(updater::latest_url()).send() {
        Ok(r) => r,
        Err(e) => return LatestFetch::Fail(e.to_string()),
    };
    let status = resp.status();
    if status.as_u16() == 404 {
        return LatestFetch::NotFound;
    }
    if !status.is_success() {
        return LatestFetch::Fail(format!("HTTP {status}"));
    }
    match resp.bytes() {
        Ok(b) if b.len() > updater::MAX_LATEST_BYTES => LatestFetch::Fail("응답이 너무 큼".into()),
        Ok(b) => match String::from_utf8(b.to_vec()) {
            Ok(s) => LatestFetch::Ok(s),
            Err(e) => LatestFetch::Fail(e.to_string()),
        },
        Err(e) => LatestFetch::Fail(e.to_string()),
    }
}

fn refresh_changelog(app: &AppHandle) {
    match http_get(&updater::changelog_url(), updater::MAX_CHANGELOG_BYTES) {
        Ok(raw) => match updater::parse_changelog(&raw) {
            Ok(c) => {
                *app.state::<AppState>().changelog.lock().unwrap() = c;
                let _ = app.emit("changelog-updated", true);
            }
            Err(e) => eprintln!("[overlay] changelog 거부(기본 내역 유지): {e}"),
        },
        Err(e) => eprintln!("[overlay] changelog 받기 실패(기본 내역 유지): {e}"),
    }
}

fn do_update_check(app: &AppHandle) {
    if app.state::<AppState>().updating.load(Ordering::SeqCst) {
        return;
    }
    set_update_status(app, UpdateStatus::Checking);
    refresh_changelog(app);
    let current = app.state::<AppState>().version.clone();
    match fetch_latest_raw() {
        LatestFetch::NotFound => {
            eprintln!("[overlay] latest.json 404 — 아직 서버에 배포 전(화면상 최신).");
            set_update_status(app, UpdateStatus::UpToDate);
        }
        LatestFetch::Fail(e) => {
            eprintln!("[overlay] 업데이트 확인 실패: {e}");
            set_update_status(app, UpdateStatus::Error { message: "확인 실패".into() });
        }
        LatestFetch::Ok(raw) => match updater::parse_latest(&raw) {
            Err(e) => {
                eprintln!("[overlay] latest.json 형식 오류: {e}");
                set_update_status(app, UpdateStatus::Error { message: "확인 실패".into() });
            }
            Ok(l) => {
                if version::is_newer(&l.version, &current) {
                    set_update_status(
                        app,
                        UpdateStatus::Available {
                            label: version::version_label(&l.version),
                            version: l.version,
                        },
                    );
                } else {
                    set_update_status(app, UpdateStatus::UpToDate);
                }
            }
        },
    }
}

fn maybe_check_update(app: &AppHandle, manual: bool) {
    let state = app.state::<AppState>();
    if state.updating.load(Ordering::SeqCst) {
        return;
    }
    let now = now_ms();
    if !manual {
        let last = state.last_check_ms.load(Ordering::SeqCst);
        if last != 0 && now.saturating_sub(last) < UPDATE_MIN_GAP_SECS * 1000 {
            return;
        }
    }
    state.last_check_ms.store(now, Ordering::SeqCst);
    let app2 = app.clone();
    std::thread::spawn(move || do_update_check(&app2));
}

fn http_get(url: &str, max_bytes: usize) -> Result<String, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(FETCH_TIMEOUT_SECS))
        .user_agent(concat!("kkaebigg-overlay/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client.get(url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let bytes = resp.bytes().map_err(|e| e.to_string())?;
    if bytes.len() > max_bytes {
        return Err("응답이 너무 큼".into());
    }
    String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
}

fn fetch_remote() -> Result<String, String> {
    http_get(REMOTE_URL, MAX_REMOTE_BYTES)
}

fn fetch_remote_shops() -> Result<String, String> {
    http_get(REMOTE_SHOPS_URL, MAX_REMOTE_SHOPS_BYTES)
}

fn apply_remote(app: &AppHandle, raw: &str) {
    let state = app.state::<AppState>();
    let outcome = {
        let current = state.tasks.lock().unwrap().clone();
        let (next, outcome) = tasklist::replace_if_valid(current, raw);
        if matches!(outcome, ReplaceOutcome::Replaced) {
            *state.tasks.lock().unwrap() = next.clone();
            state.settings.lock().unwrap().cached_list = Some(next);
        }
        outcome
    };
    match outcome {
        ReplaceOutcome::Replaced => {
            persist(&state);
            let _ = app.emit("tasks-updated", snapshot(&state));
        }
        ReplaceOutcome::Rejected(e) => {
            eprintln!("[overlay] 원격 목록 거부(현재 목록 유지): {e}");
        }
    }
}

fn apply_remote_shops(app: &AppHandle, raw: &str) {
    let state = app.state::<AppState>();
    let outcome = {
        let current = state.shops.lock().unwrap().clone();
        let (next, outcome) = shops::replace_if_valid(current, raw);
        if matches!(outcome, shops::ReplaceOutcome::Replaced) {
            *state.shops.lock().unwrap() = next.clone();
            state.settings.lock().unwrap().cached_shops = Some(next);
        }
        outcome
    };
    match outcome {
        shops::ReplaceOutcome::Replaced => {
            persist(&state);
            if state.shop_view.lock().unwrap().is_some() {
                let _ = app.emit_to(SHOP, "shop-data", true);
            }
        }
        shops::ReplaceOutcome::Rejected(e) => {
            eprintln!("[overlay] 원격 상점본 거부(현재 상점본 유지): {e}");
        }
    }
}

fn start_fetch_loop(app: AppHandle) {
    std::thread::spawn(move || loop {
        match fetch_remote() {
            Ok(raw) => apply_remote(&app, &raw),
            Err(e) => eprintln!("[overlay] 원격 목록 받기 실패(마지막 저장본/기본 목록 사용): {e}"),
        }
        match fetch_remote_shops() {
            Ok(raw) => apply_remote_shops(&app, &raw),
            Err(e) => eprintln!("[overlay] 원격 상점본 받기 실패(마지막 저장본/기본본 사용): {e}"),
        }
        std::thread::sleep(Duration::from_secs(FETCH_INTERVAL_SECS));
    });
}

fn register_hotkey(app: &AppHandle, spec: &str) -> Result<(), String> {
    let shortcut: Shortcut = spec.parse().map_err(|_| format!("단축키 형식 오류: {spec}"))?;
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();
    gs.register(shortcut).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_state(state: tauri::State<AppState>) -> StatePayload {
    snapshot(&state)
}

#[tauri::command]
fn toggle_check(id: String, state: tauri::State<AppState>) -> bool {
    let now = schedule::now_kst();
    let period = {
        let tasks = state.tasks.lock().unwrap();
        tasks
            .items
            .iter()
            .find(|it| it.id == id)
            .map(|it| (it.period.clone(), tasks.reset.clone()))
    };
    let Some((period, reset)) = period else {
        return false;
    };
    let new_checked;
    {
        let mut settings = state.settings.lock().unwrap();
        let currently = settings
            .checks
            .get(&id)
            .map(|ts| schedule::check_valid(now, &period, &reset, *ts))
            .unwrap_or(false);
        if currently {
            settings.checks.remove(&id);
            new_checked = false;
        } else if let Some(cur) = schedule::period_start(now, &period, &reset) {
            settings.checks.insert(id.clone(), cur);
            new_checked = true;
        } else {
            new_checked = false;
        }
    }
    persist(&state);
    new_checked
}

#[tauri::command]
fn set_opacity(value: f64, app: AppHandle, state: tauri::State<AppState>) -> f64 {
    let v = config::clamp_opacity(value);
    state.settings.lock().unwrap().opacity = v;
    persist(&state);
    emit_opacity(&app, v);
    v
}

#[tauri::command]
fn preview_opacity(value: f64, app: AppHandle) {
    emit_opacity(&app, config::clamp_opacity(value));
}

fn emit_opacity(app: &AppHandle, v: f64) {
    let _ = app.emit_to(MAIN, "overlay-opacity", v);
    let _ = app.emit_to(SHOP, "shop-opacity", v);
    let _ = app.emit_to(BOX, "box-opacity", v);
}

#[tauri::command]
fn set_always_on_top(value: bool, app: AppHandle, state: tauri::State<AppState>) {
    state.settings.lock().unwrap().always_on_top = value;
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.set_always_on_top(value);
    }
    if let Some(w) = app.get_webview_window(SHOP) {
        let _ = w.set_always_on_top(value);
    }
    if let Some(w) = app.get_webview_window(BOX) {
        let _ = w.set_always_on_top(value);
    }
    if let Some(w) = app.get_webview_window(SETTINGS) {
        let _ = w.set_always_on_top(value);
    }
    persist(&state);
}

#[tauri::command]
fn set_no_activate(value: bool, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    if let Some(w) = app.get_webview_window(MAIN) {
        apply_no_activate(&w, value)?;
    }
    if let Some(w) = app.get_webview_window(SHOP) {
        let _ = apply_no_activate(&w, value);
    }
    state.settings.lock().unwrap().no_activate = value;
    persist(&state);
    Ok(())
}

#[tauri::command]
fn set_autostart(value: bool, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let mgr = app.autolaunch();
    let res = if value { mgr.enable() } else { mgr.disable() };
    res.map_err(|e| e.to_string())?;
    state.settings.lock().unwrap().autostart = value;
    persist(&state);
    Ok(())
}

#[tauri::command]
fn set_hotkey(value: String, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    register_hotkey(&app, &value)?;
    state.settings.lock().unwrap().hotkey = value;
    persist(&state);
    Ok(())
}

#[tauri::command]
fn set_visibility(id: String, value: bool, state: tauri::State<AppState>) {
    state.settings.lock().unwrap().visibility.insert(id, value);
    persist(&state);
}

#[tauri::command]
fn refresh_now(app: AppHandle) {
    std::thread::spawn(move || {
        match fetch_remote() {
            Ok(raw) => apply_remote(&app, &raw),
            Err(e) => eprintln!("[overlay] 수동 새로고침 실패: {e}"),
        }
        match fetch_remote_shops() {
            Ok(raw) => apply_remote_shops(&app, &raw),
            Err(e) => eprintln!("[overlay] 수동 상점본 새로고침 실패: {e}"),
        }
    });
}

#[tauri::command]
fn open_shop(shop_id: String, period: String, app: AppHandle, state: tauri::State<AppState>) {
    if !state.shops.lock().unwrap().shops.contains_key(&shop_id) {
        return;
    }
    let visible = app
        .get_webview_window(SHOP)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    let same = state
        .shop_view
        .lock()
        .unwrap()
        .as_ref()
        .map(|v| v.shop_id == shop_id)
        .unwrap_or(false);
    if same && visible {
        close_shop_window(&app);
        return;
    }
    *state.shop_view.lock().unwrap() = Some(ShopView { shop_id, period });
    close_box_window(&app);
    show_shop_window(&app);
    emit_shop_view(&app);
}

#[tauri::command]
fn close_shop(app: AppHandle) {
    close_shop_window(&app);
}

#[tauri::command]
fn get_shop_payload(state: tauri::State<AppState>) -> Option<ShopPayload> {
    let view = state.shop_view.lock().unwrap();
    let v = view.as_ref()?;
    let shops = state.shops.lock().unwrap();
    let shop = shops.shops.get(&v.shop_id)?.clone();
    let settings = state.settings.lock().unwrap();
    Some(ShopPayload {
        shop,
        boxes: shops.boxes.clone(),
        period: v.period.clone(),
        opacity: settings.opacity,
        side: settings.shop_side.clone(),
    })
}

#[tauri::command]
fn set_shop_side(value: String, app: AppHandle, state: tauri::State<AppState>) {
    let v = if value == "right" { "right" } else { "left" };
    state.settings.lock().unwrap().shop_side = v.to_string();
    persist(&state);
    reposition_shop_if_open(&app);
}

#[tauri::command]
fn show_box(
    box_id: String,
    name: String,
    pin: bool,
    app: AppHandle,
    state: tauri::State<AppState>,
) {
    if !state.shops.lock().unwrap().boxes.contains_key(&box_id) {
        return;
    }
    state.box_hide_gen.fetch_add(1, Ordering::SeqCst);
    {
        let mut view = state.box_view.lock().unwrap();
        if let Some(cur) = view.as_ref() {
            if cur.pinned {
                if !pin {
                    return;
                }
                if cur.box_id == box_id {
                    drop(view);
                    close_box_window(&app);
                    return;
                }
            }
        }
        let target_h = view.as_ref().map(|v| v.target_h).unwrap_or(BOX_H_DEFAULT_LOGICAL);
        *view = Some(BoxView {
            box_id,
            name,
            pinned: pin,
            target_h,
        });
    }
    show_box_window(&app);
}

#[tauri::command]
fn request_close_box(app: AppHandle, state: tauri::State<AppState>) {
    if state.box_view.lock().unwrap().as_ref().map(|v| v.pinned).unwrap_or(true) {
        return;
    }
    let gen = state.box_hide_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let app2 = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(BOX_GRACE_MS));
        let st = app2.state::<AppState>();
        if st.box_hide_gen.load(Ordering::SeqCst) != gen {
            return;
        }
        if st.box_view.lock().unwrap().as_ref().map(|v| v.pinned).unwrap_or(true) {
            return;
        }
        close_box_window(&app2);
    });
}

#[tauri::command]
fn cancel_close_box(state: tauri::State<AppState>) {
    state.box_hide_gen.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
fn close_box(app: AppHandle) {
    close_box_window(&app);
}

#[tauri::command]
fn get_box_payload(state: tauri::State<AppState>) -> Option<BoxPayload> {
    let view = state.box_view.lock().unwrap();
    let v = view.as_ref()?;
    let shops = state.shops.lock().unwrap();
    let def = shops.boxes.get(&v.box_id)?.clone();
    let opacity = state.settings.lock().unwrap().opacity;
    Some(BoxPayload {
        def,
        name: v.name.clone(),
        pinned: v.pinned,
        opacity,
    })
}

#[tauri::command]
fn set_box_height(value: f64, app: AppHandle, state: tauri::State<AppState>) {
    {
        let mut view = state.box_view.lock().unwrap();
        let Some(v) = view.as_mut() else { return };
        v.target_h = value.clamp(40.0, 2000.0);
    }
    position_box_window(&app);
}

#[tauri::command]
fn start_drag(app: AppHandle) {
    if let Some(w) = app.get_webview_window(MAIN) {
        let _ = w.start_dragging();
    }
}

#[tauri::command]
fn hide_window(app: AppHandle) {
    hide_window_handle(&app);
}

#[tauri::command]
fn collapse(app: AppHandle) {
    collapse_window(&app);
}

#[tauri::command]
fn expand(app: AppHandle) {
    expand_window(&app);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    quit(&app);
}

#[tauri::command]
fn toggle_settings(app: AppHandle) {
    toggle_settings_window(&app);
}

#[tauri::command]
fn close_settings(app: AppHandle) {
    hide_settings_window(&app);
}

#[tauri::command]
fn get_update_status(state: tauri::State<AppState>) -> UpdateStatus {
    state.update_status.lock().unwrap().clone()
}

#[tauri::command]
fn get_changelog(state: tauri::State<AppState>) -> updater::Changelog {
    state.changelog.lock().unwrap().clone()
}

#[tauri::command]
fn check_update(app: AppHandle) {
    maybe_check_update(&app, true);
}

#[tauri::command]
async fn start_update(app: AppHandle) -> Result<(), String> {
    {
        let state = app.state::<AppState>();
        if state.updating.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
    }
    let result = run_download_install(&app).await;
    app.state::<AppState>().updating.store(false, Ordering::SeqCst);
    match result {
        Ok(true) => Ok(()),
        Ok(false) => Ok(()),
        Err(e) => {
            eprintln!("[overlay] 업데이트 설치 실패: {e}");
            set_update_status(&app, UpdateStatus::Error { message: "업데이트 실패".into() });
            Err("업데이트 실패".into())
        }
    }
}

async fn run_download_install(app: &AppHandle) -> Result<bool, String> {
    // User-Agent 이름표로 서버가 실행 인원을 센다.
    let upd = app
        .updater_builder()
        .header(
            "User-Agent",
            concat!("kkaebigg-overlay/", env!("CARGO_PKG_VERSION")),
        )
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?;
    let update = upd.check().await.map_err(|e| e.to_string())?;
    let Some(update) = update else {
        set_update_status(app, UpdateStatus::UpToDate);
        return Ok(true);
    };
    set_update_status(app, UpdateStatus::Downloading { percent: 0 });

    let total = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let got = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
    let last_pct = std::sync::Arc::new(AtomicU64::new(u64::MAX));
    let app_cb = app.clone();
    let (total_c, got_c, last_c) = (total.clone(), got.clone(), last_pct.clone());

    update
        .download_and_install(
            move |chunk, content_len| {
                if let Some(len) = content_len {
                    total_c.store(len, Ordering::SeqCst);
                }
                let g = got_c.fetch_add(chunk as u64, Ordering::SeqCst) + chunk as u64;
                let t = total_c.load(Ordering::SeqCst);
                let pct = g.min(t).saturating_mul(100).checked_div(t).unwrap_or(0) as u32;
                if last_c.swap(pct as u64, Ordering::SeqCst) != pct as u64 {
                    set_update_status(&app_cb, UpdateStatus::Downloading { percent: pct });
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;

    // app.restart() 는 돌아오지 않는다(반환 ! 가 Result 로 coerce).
    app.restart()
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_window(app);
        }))
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_window(app);
                    }
                })
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let config_path = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir())
                .join("settings.json");

            let mut settings = config::load(&config_path);

            let tasks = match settings.cached_list.clone() {
                Some(list) if tasklist::validate(&list).is_ok() => list,
                _ => bundled_tasks(),
            };
            let shop_data = match settings.cached_shops.clone() {
                Some(s) if shops::validate(&s).is_ok() => s,
                _ => bundled_shops(),
            };

            let now = schedule::now_kst();
            settings.checks.retain(|id, ts| {
                tasks
                    .items
                    .iter()
                    .find(|it| it.id == *id)
                    .map(|it| schedule::check_valid(now, &it.period, &tasks.reset, *ts))
                    .unwrap_or(false)
            });

            // 웹뷰가 get_state 를 부르기 전에 등록이 끝나 있어야 한다.
            app.manage(AppState {
                settings: Mutex::new(settings),
                tasks: Mutex::new(tasks),
                shops: Mutex::new(shop_data),
                shop_view: Mutex::new(None),
                box_view: Mutex::new(None),
                box_hide_gen: AtomicU64::new(0),
                config_path,
                version: app.package_info().version.to_string(),
                bounds_dirty: AtomicBool::new(false),
                collapsed: AtomicBool::new(false),
                update_status: Mutex::new(UpdateStatus::Idle),
                changelog: Mutex::new(updater::embedded_changelog()),
                updating: AtomicBool::new(false),
                last_check_ms: AtomicU64::new(0),
            });
            let state = app.state::<AppState>();

            if let Some(w) = app.get_webview_window(MAIN) {
                let (monitors, primary) = collect_monitors(&w);
                let bounds = {
                    let mut s = state.settings.lock().unwrap();
                    let b = match s.bounds {
                        Some(saved) => geometry::correct_bounds(saved, &monitors, primary),
                        None => {
                            // 새 설치: 13줄이 보이는 기본 높이를 작업영역 안에서 정해 좌상단에 둔다.
                            let m = monitors.get(primary).copied().unwrap_or(Rect::new(0, 0, 1920, 1040));
                            let (areas, aprimary) = collect_work_areas(&w);
                            let work = areas
                                .get(aprimary)
                                .copied()
                                .unwrap_or(Rect::new(m.x, m.y, m.w, (m.h - TASKBAR_INSET).max(320)));
                            let scale = w.scale_factor().unwrap_or(1.0);
                            let h = geometry::default_main_height_phys(work.h, scale);
                            let wpx = (geometry::DEFAULT_MAIN_W as f64 * scale).round() as i32;
                            Rect::new(work.x, work.y, wpx, h)
                        }
                    };
                    s.bounds = Some(b);
                    b
                };
                apply_bounds(&w, bounds);
                let (always, noact) = {
                    let s = state.settings.lock().unwrap();
                    (s.always_on_top, s.no_activate)
                };
                let _ = w.set_always_on_top(always);
                if noact {
                    if let Err(e) = apply_no_activate(&w, true) {
                        eprintln!("[overlay] NOACTIVATE 적용 실패: {e}");
                    }
                }
                let _ = w.show();
            }

            remove_legacy_autostart();

            {
                use tauri_plugin_autostart::ManagerExt;
                let mgr = app.autolaunch();
                let enabled = mgr.is_enabled().unwrap_or(false);
                let want = state.settings.lock().unwrap().autostart;
                if want && !enabled {
                    let _ = mgr.enable();
                } else if !want && enabled {
                    let _ = mgr.disable();
                }
            }

            {
                let hotkey = state.settings.lock().unwrap().hotkey.clone();
                if let Err(e) = register_hotkey(&handle, &hotkey) {
                    eprintln!("[overlay] 전역 단축키 등록 실패({}): 설정에서 바꿔 주세요.", e);
                    let _ = handle.emit("hotkey-failed", hotkey);
                }
            }

            let show_i = MenuItem::with_id(app, "show", "보이기", true, None::<&str>)?;
            let hide_i = MenuItem::with_id(app, "hide", "숨기기", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&show_i, &hide_i, &sep, &quit_i])?;
            let _tray = TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip("깨비지지 오버레이")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => show_window(app),
                    "hide" => hide_window_handle(app),
                    "quit" => quit(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_window(tray.app_handle());
                    }
                })
                .build(app)?;

            persist(&state);
            start_fetch_loop(handle.clone());

            {
                let uh = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(4));
                    loop {
                        uh.state::<AppState>().last_check_ms.store(now_ms(), Ordering::SeqCst);
                        do_update_check(&uh);
                        std::thread::sleep(Duration::from_secs(UPDATE_CHECK_SECS));
                    }
                });
            }
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(SAVE_INTERVAL_MS));
                let state = handle.state::<AppState>();
                if state.bounds_dirty.swap(false, Ordering::SeqCst) {
                    persist(&state);
                }
            });
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == SETTINGS {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    hide_settings_window(window.app_handle());
                }
                return;
            }
            if window.label() == BOX {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    close_box_window(window.app_handle());
                }
                return;
            }
            if window.label() == SHOP {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    close_shop_window(window.app_handle());
                }
                return;
            }
            if window.label() != MAIN {
                return;
            }
            match event {
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = window.hide();
                    close_shop_window(window.app_handle());
                }
                WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                    let app = window.app_handle();
                    let state = app.state::<AppState>();
                    if state.collapsed.load(Ordering::SeqCst) || window.is_minimized().unwrap_or(false) {
                        return;
                    }
                    if let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) {
                        let r = Rect::new(pos.x, pos.y, size.width as i32, size.height as i32);
                        state.settings.lock().unwrap().bounds = Some(r);
                        state.bounds_dirty.store(true, Ordering::SeqCst);
                    }
                    reposition_shop_if_open(app);
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            toggle_check,
            set_opacity,
            preview_opacity,
            set_always_on_top,
            set_no_activate,
            set_autostart,
            set_hotkey,
            set_visibility,
            refresh_now,
            start_drag,
            hide_window,
            collapse,
            expand,
            quit_app,
            open_shop,
            close_shop,
            get_shop_payload,
            set_shop_side,
            show_box,
            request_close_box,
            cancel_close_box,
            close_box,
            get_box_payload,
            set_box_height,
            toggle_settings,
            close_settings,
            get_update_status,
            get_changelog,
            check_update,
            start_update
        ])
        .run(tauri::generate_context!())
        .expect("오버레이 실행 실패");
}
