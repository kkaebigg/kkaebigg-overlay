
mod config;
mod follow;
mod gametrack;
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
use tasklist::TaskList;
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
const TILE_MARGIN: f64 = 16.0;
// 위치 따라가기는 이벤트 훅(SetWinEventHook)이 즉시 처리하므로, 폴링은
// 포그라운드·최소화·게임 찾기(표시/숨김)용으로만 느리게 돈다.
const GAME_POLL_MS: u64 = 100;
const GAME_TILE_MARGIN: i32 = 16;
const DEFAULT_GAME_PROC: &str = "dokkaebi.exe";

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
    // 트레이로 숨긴 상태. 켜져 있으면 따라가기 루프가 창을 다시 띄우지 않는다.
    hidden: AtomicBool,
    // 트레이/단축키로 막 복귀한 직후. 게임이 맨 앞으로 올 때까지 포그라운드 규칙과 무관하게 보인다.
    force_show: AtomicBool,
    update_status: Mutex<UpdateStatus>,
    changelog: Mutex<updater::Changelog>,
    updating: AtomicBool,
    last_check_ms: AtomicU64,
    game_proc: String,
    game_rect: Mutex<Option<Rect>>,
    tile_prog_pos: Mutex<Option<Rect>>,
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
    tile_size: f64,
    overlay_mode: String,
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
        tile_size: settings.tile_size,
        overlay_mode: config::resolve_overlay_mode(&settings.overlay_mode),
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
    state.settings.lock().unwrap().collapsed = true;
    let _ = app.emit("collapsed", true);
    let scale = m.scale_factor();
    let tile_size = state.settings.lock().unwrap().tile_size;
    let a = m.work_area();
    let work = Rect::new(a.position.x, a.position.y, a.size.width as i32, a.size.height as i32);
    let _ = w.set_resizable(false);
    let _ = w.set_min_size(None::<LogicalSize<f64>>);
    if is_inside_mode(&state) {
        // 크기만 아이콘 크기로 줄인다. 위치는 아래 따라가기(game_tile 기본=왼쪽 가운데)가 정하고,
        // set_tile_pos 로 옮기므로 Moved 핸들러가 이를 사용자 드래그로 오인해 game_tile 을
        // 덮어쓰지 않는다. (예전엔 여기서 우측 하단 tile_rect 로 먼저 옮겨 game_tile 이 오염됐다.)
        let s = (tile_size * scale).round() as i32;
        let _ = w.set_size(PhysicalSize { width: s.max(1) as u32, height: s.max(1) as u32 });
        persist(&state);
        // 게임이 켜져 있으면 접자마자 게임 창에 붙여 깜빡임을 줄인다.
        #[cfg(windows)]
        {
            let mut cache: isize = 0;
            let gs = gametrack::query(&state.game_proc, &mut cache);
            apply_game_follow(app, gs);
            // 게임을 못 찾았으면 아이콘이 화면 밖일 수 있으니 안쪽으로만 당긴다(game_tile 은 건드리지 않음).
            if state.game_rect.lock().unwrap().is_none() {
                if let Ok(pos) = w.outer_position() {
                    let (monitors, primary) = collect_monitors(&w);
                    let placed = geometry::clamp_tile_to_monitors(
                        Rect::new(pos.x, pos.y, s, s),
                        &monitors,
                        primary,
                    );
                    set_tile_pos(app, &w, placed);
                }
            }
        }
    } else {
        // 게임 밖(기존 v1): 저장된 자유 위치(없으면 우측 하단), 현재 아이콘 크기로.
        let s = (tile_size * scale).round() as i32;
        let saved = state.settings.lock().unwrap().tile_pos;
        let base = match saved {
            Some(p) => Rect::new(p.x, p.y, s, s),
            None => geometry::tile_rect(work, scale, tile_size, TILE_MARGIN),
        };
        let (monitors, primary) = collect_monitors(&w);
        let placed = geometry::clamp_tile_to_monitors(base, &monitors, primary);
        apply_bounds(&w, placed);
        state.settings.lock().unwrap().tile_pos = Some(placed);
        persist(&state);
    }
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
        let bounds = if is_inside_mode(&state) {
            // 게임 안: 아이콘이 있던 자리에서 오른쪽 아래로 펼친다(좌상단 = 아이콘 좌상단).
            let icon = match (w.outer_position(), w.outer_size()) {
                (Ok(p), Ok(sz)) => Rect::new(p.x, p.y, sz.width as i32, sz.height as i32),
                _ => saved,
            };
            let area = state.game_rect.lock().unwrap().unwrap_or_else(|| {
                let (areas, aprimary) = collect_work_areas(&w);
                if areas.is_empty() {
                    Rect::new(0, 0, 1920, 1040)
                } else {
                    geometry::host_area(&icon, &areas, aprimary)
                }
            });
            let placed = geometry::expand_bounds(icon, saved.w, saved.h, area);
            geometry::correct_bounds(placed, &monitors, primary)
        } else {
            // 게임 밖(기존 v1): 저장된 펼침 위치를 화면 안으로 보정.
            geometry::correct_bounds(saved, &monitors, primary)
        };
        // 펼치기 전에 collapsed 를 내려, apply_bounds 의 Moved 가 접힌-아이콘 저장 경로로 잘못 가지 않게 한다.
        state.collapsed.store(false, Ordering::SeqCst);
        apply_bounds(&w, bounds);
        state.settings.lock().unwrap().bounds = Some(bounds);
    } else {
        state.collapsed.store(false, Ordering::SeqCst);
    }
    let _ = w.set_min_size(Some(LogicalSize::new(MIN_SIZE.0, MIN_SIZE.1)));
    let _ = w.set_resizable(true);
    state.collapsed.store(false, Ordering::SeqCst);
    state.force_show.store(false, Ordering::SeqCst);
    // 펼친 창은 따라가지 않는다: 이벤트 훅의 위치 이동을 즉시 끈다.
    #[cfg(windows)]
    follow::follow().set_enabled(false);
    {
        let mut s = state.settings.lock().unwrap();
        s.collapsed = false;
    }
    state.bounds_dirty.store(true, Ordering::SeqCst);
    let _ = app.emit("collapsed", false);
}

fn quit(app: &AppHandle) {
    persist(&app.state::<AppState>());
    app.exit(0);
}

#[cfg(windows)]
fn tile_size_phys(app: &AppHandle) -> Option<(i32, i32)> {
    let w = app.get_webview_window(MAIN)?;
    let s = w.outer_size().ok()?;
    Some((s.width as i32, s.height as i32))
}

/// 저장된 상대 위치(game_tile)를 돌려준다. 없으면 기본값(왼쪽 가운데)을 만들어 저장하고 돌려준다.
#[cfg(windows)]
fn resolve_game_rel(app: &AppHandle, game: Rect, tw: i32, th: i32) -> (i32, i32) {
    let state = app.state::<AppState>();
    let mut settings = state.settings.lock().unwrap();
    match settings.game_tile {
        Some(t) => (t.rel_x, t.rel_y),
        None => {
            let (dx, dy) =
                geometry::default_rel_left_center(game.w, game.h, tw, th, GAME_TILE_MARGIN);
            settings.game_tile = Some(config::GameTile { rel_x: dx, rel_y: dy });
            state.bounds_dirty.store(true, Ordering::SeqCst);
            (dx, dy)
        }
    }
}

/// 게임 rect + 아이콘 크기 기준으로 가야 할 절대 위치. 저장된 상대 위치가 없으면 기본값을 만들어 저장한다.
#[cfg(windows)]
fn game_tile_target_sized(app: &AppHandle, game: Rect, tw: i32, th: i32) -> Rect {
    let (rx, ry) = resolve_game_rel(app, game, tw, th);
    geometry::tile_follow(game, tw, th, rx, ry)
}

/// 게임 rect 기준으로 아이콘이 가야 할 절대 위치(현재 창 크기 사용).
#[cfg(windows)]
fn game_tile_target(app: &AppHandle, game: Rect) -> Option<Rect> {
    let (tw, th) = tile_size_phys(app)?;
    Some(game_tile_target_sized(app, game, tw, th))
}

#[cfg(windows)]
fn set_tile_pos(app: &AppHandle, w: &tauri::WebviewWindow, target: Rect) {
    let same = w
        .outer_position()
        .map(|p| p.x == target.x && p.y == target.y)
        .unwrap_or(false);
    if same {
        return;
    }
    *app.state::<AppState>().tile_prog_pos.lock().unwrap() = Some(target);
    let _ = w.set_position(PhysicalPosition { x: target.x, y: target.y });
}

/// 접힌 아이콘 크기를 즉시 반영한다(설정값 기준). 숨긴 동안엔 크기만, 아니면 위치도 맞춘다.
#[cfg(windows)]
fn apply_tile_size(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.collapsed.load(Ordering::SeqCst) {
        return;
    }
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let Ok(Some(m)) = w.current_monitor().or_else(|_| w.primary_monitor()) else { return };
    let scale = m.scale_factor();
    let s = (state.settings.lock().unwrap().tile_size * scale).round() as i32;
    let _ = w.set_size(PhysicalSize { width: s.max(1) as u32, height: s.max(1) as u32 });
    if state.hidden.load(Ordering::SeqCst) {
        return;
    }
    if is_inside_mode(&state) {
        if let Some(game) = *state.game_rect.lock().unwrap() {
            let target = game_tile_target_sized(app, game, s, s);
            set_tile_pos(app, &w, target);
            return;
        }
    }
    // 게임 밖, 또는 게임 안이지만 게임 미발견: 현재 위치 유지하며 화면 안으로 clamp.
    if let Ok(pos) = w.outer_position() {
        let (monitors, primary) = collect_monitors(&w);
        let placed =
            geometry::clamp_tile_to_monitors(Rect::new(pos.x, pos.y, s, s), &monitors, primary);
        set_tile_pos(app, &w, placed);
        if !is_inside_mode(&state) {
            state.settings.lock().unwrap().tile_pos = Some(placed);
            state.bounds_dirty.store(true, Ordering::SeqCst);
        }
    }
}

#[cfg(not(windows))]
fn apply_tile_size(_app: &AppHandle) {}

/// 방식 전환 시 접힌 아이콘을 새 방식대로 다시 배치한다.
#[cfg(windows)]
fn reposition_collapsed_for_mode(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.collapsed.load(Ordering::SeqCst) || state.hidden.load(Ordering::SeqCst) {
        return;
    }
    let Some(w) = app.get_webview_window(MAIN) else { return };
    if is_inside_mode(&state) {
        let mut cache: isize = 0;
        let gs = gametrack::query(&state.game_proc, &mut cache);
        apply_game_follow(app, gs);
        return;
    }
    // 게임 밖: 저장된 자유 위치(없으면 현재 위치)로, 화면 안으로 clamp.
    let Ok(Some(m)) = w.current_monitor().or_else(|_| w.primary_monitor()) else { return };
    let scale = m.scale_factor();
    let s = (state.settings.lock().unwrap().tile_size * scale).round() as i32;
    let saved = state.settings.lock().unwrap().tile_pos;
    let base = match saved.or_else(|| {
        w.outer_position().ok().map(|p| Rect::new(p.x, p.y, s, s))
    }) {
        Some(p) => Rect::new(p.x, p.y, s, s),
        None => return,
    };
    let (monitors, primary) = collect_monitors(&w);
    let placed = geometry::clamp_tile_to_monitors(base, &monitors, primary);
    let _ = w.set_size(PhysicalSize { width: s.max(1) as u32, height: s.max(1) as u32 });
    set_tile_pos(app, &w, placed);
    state.settings.lock().unwrap().tile_pos = Some(placed);
    state.bounds_dirty.store(true, Ordering::SeqCst);
    if !w.is_visible().unwrap_or(true) {
        let _ = w.show();
    }
}

#[cfg(not(windows))]
fn reposition_collapsed_for_mode(_app: &AppHandle) {}

/// 게임 창에 맞춰 메인 창(접힌 아이콘·펼친 창 공통)의 숨김·표시를 갱신한다.
/// 접힌 상태에서는 아이콘 위치도 게임 창을 따라 옮긴다(펼친 창은 위치를 건드리지 않음).
/// 표시 규칙: 게임/우리 창이 앞이거나, 다른 창이 앞이라도 그 창이 게임 클라이언트 영역과
/// 겹치지 않으면 보인다. 겹치면 숨긴다. 게임 최소화면 숨김. 트레이로 숨긴 동안(hidden)엔
/// 창을 건드리지 않고, 복귀 직후(force_show)엔 게임이 한 번 맨 앞으로 올 때까지 계속 보인다.
#[cfg(windows)]
fn apply_game_follow(app: &AppHandle, gs: gametrack::GameState) {
    let state = app.state::<AppState>();
    if state.hidden.load(Ordering::SeqCst) {
        return;
    }
    let collapsed = state.collapsed.load(Ordering::SeqCst);
    let Some(w) = app.get_webview_window(MAIN) else { return };
    match gs {
        gametrack::GameState::Visible { rect: game, pid } => {
            *state.game_rect.lock().unwrap() = Some(game);
            let fg = gametrack::foreground_info();
            let natural =
                geometry::visible_over_game(fg.pid, fg.rect, game, pid, std::process::id());
            let (show, new_force) =
                geometry::visible_with_force(natural, state.force_show.load(Ordering::SeqCst));
            state.force_show.store(new_force, Ordering::SeqCst);
            if show {
                if !w.is_visible().unwrap_or(true) {
                    let _ = w.show();
                }
                // 위치 따라가기는 접힌 아이콘만. 펼친 창은 펼친 자리를 그대로 둔다.
                // 이동은 Win32 SetWindowPos(follow) 로 바로 — Tauri set_position 지연을 피한다.
                // 게임 창이 움직이는 동안엔 이벤트 훅(follow)이 매 프레임 즉시 따라붙는다.
                if collapsed {
                    if let Some((tw, th)) = tile_size_phys(app) {
                        let (rx, ry) = resolve_game_rel(app, game, tw, th);
                        let ff = follow::follow();
                        ff.set_params(rx, ry, tw);
                        ff.set_enabled(true);
                        let target = geometry::tile_follow(game, tw, th, rx, ry);
                        follow::move_to(target);
                    }
                } else {
                    follow::follow().set_enabled(false);
                }
            } else {
                follow::follow().set_enabled(false);
                if w.is_visible().unwrap_or(false) {
                    let _ = w.hide();
                }
            }
        }
        gametrack::GameState::Minimized => {
            *state.game_rect.lock().unwrap() = None;
            follow::follow().set_enabled(false);
            if w.is_visible().unwrap_or(false) {
                let _ = w.hide();
            }
        }
        gametrack::GameState::NotFound => {
            // 게임을 못 찾으면 v1 과 동일: 창은 보이게 두되 위치는 건드리지 않는다.
            *state.game_rect.lock().unwrap() = None;
            state.force_show.store(false, Ordering::SeqCst);
            follow::follow().set_enabled(false);
            if !w.is_visible().unwrap_or(true) {
                let _ = w.show();
            }
        }
    }
}

#[cfg(windows)]
fn start_game_follow(app: AppHandle) {
    // 우리 창 HWND 를 훅에 등록하고(이동 대상), 위치 이벤트 전용 스레드를 띄운다.
    if let Some(w) = app.get_webview_window(MAIN) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        if let Ok(h) = w.window_handle() {
            if let RawWindowHandle::Win32(hh) = h.as_raw() {
                follow::follow().set_our_hwnd(hh.hwnd.get());
            }
        }
    }
    follow::start_thread();
    let proc = app.state::<AppState>().game_proc.clone();
    std::thread::spawn(move || {
        let mut cached: isize = 0;
        let mut tick: u64 = 0;
        let mut last_pid: u32 = 0;
        loop {
            std::thread::sleep(Duration::from_millis(GAME_POLL_MS));
            tick = tick.wrapping_add(1);
            let state = app.state::<AppState>();
            // 게임 밖 방식이거나 트레이로 숨긴 동안엔 아무것도 하지 않는다(CPU 유휴).
            // 게임 안 방식에서는 접힌 아이콘·펼친 창 모두 같은 규칙으로 표시/숨김을 갱신한다.
            if !is_inside_mode(&state) || state.hidden.load(Ordering::SeqCst) {
                cached = 0;
                follow::follow().set_enabled(false);
                follow::follow().set_game_hwnd(0);
                if last_pid != 0 {
                    follow::set_game_pid(0);
                    last_pid = 0;
                }
                continue;
            }
            // 붙은 창이 없을 땐 EnumWindows 를 드물게만 돌려 CPU 를 아낀다.
            if cached == 0 && tick % 12 != 0 {
                continue;
            }
            let gs = gametrack::query(&proc, &mut cached);
            // 위치 이벤트 훅에 게임 창/pid 를 공유한다(창이 움직이면 훅이 즉시 따라감).
            match gs {
                gametrack::GameState::Visible { pid, .. } => {
                    follow::follow().set_game_hwnd(cached);
                    if pid != last_pid {
                        follow::set_game_pid(pid);
                        last_pid = pid;
                    }
                }
                _ => {
                    follow::follow().set_game_hwnd(0);
                    if last_pid != 0 {
                        follow::set_game_pid(0);
                        last_pid = 0;
                    }
                }
            }
            apply_game_follow(&app, gs);
        }
    });
}

/// 접힌 아이콘을 사용자가 드래그했을 때 위치를 저장한다.
/// 게임 안 방식이고 게임이 붙어 있으면 게임 창 안으로 clamp 하고 상대 위치(game_tile)를,
/// 그 밖(게임 밖 방식, 또는 게임 미발견)이면 화면 절대 위치(tile_pos)를 따로 저장한다.
/// 따라가기 루프/크기변경이 방금 옮긴 이동이면 아무것도 하지 않는다(무한 반복 방지).
#[cfg(windows)]
fn handle_tile_moved(window: &tauri::Window, state: &AppState, inside: bool) {
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else { return };
    // 따라가기(이벤트 훅)가 SetWindowPos 로 방금 옮긴 위치면 사용자 드래그가 아니므로 저장 안 함.
    if follow::follow().is_programmatic(pos.x, pos.y) {
        return;
    }
    if let Some(p) = *state.tile_prog_pos.lock().unwrap() {
        if p.x == pos.x && p.y == pos.y {
            return;
        }
    }
    let (tw, th) = (size.width as i32, size.height as i32);
    if inside {
        if let Some(game) = *state.game_rect.lock().unwrap() {
            let clamped = geometry::tile_follow(game, tw, th, pos.x - game.x, pos.y - game.y);
            state.settings.lock().unwrap().game_tile = Some(config::GameTile {
                rel_x: clamped.x - game.x,
                rel_y: clamped.y - game.y,
            });
            state.bounds_dirty.store(true, Ordering::SeqCst);
            if clamped.x != pos.x || clamped.y != pos.y {
                *state.tile_prog_pos.lock().unwrap() = Some(clamped);
                let _ = window.set_position(PhysicalPosition { x: clamped.x, y: clamped.y });
            }
            return;
        }
    }
    // 자유 위치 저장(게임 밖 방식, 또는 게임 안이지만 게임 미발견).
    state.settings.lock().unwrap().tile_pos = Some(Rect::new(pos.x, pos.y, tw, th));
    state.bounds_dirty.store(true, Ordering::SeqCst);
}

/// WebView2 기본 UI 끄기: 상태 표시줄(링크 hover 시 좌하단 주소), 기본 우클릭 메뉴, 브라우저 단축키.
#[cfg(windows)]
fn disable_webview_chrome(app: &AppHandle) {
    for label in [MAIN, SHOP, BOX, SETTINGS] {
        let Some(w) = app.get_webview_window(label) else { continue };
        let _ = w.with_webview(|wv| unsafe {
            use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings3;
            use windows_core::Interface;
            if let Ok(core) = wv.controller().CoreWebView2() {
                if let Ok(settings) = core.Settings() {
                    let _ = settings.SetIsStatusBarEnabled(false);
                    let _ = settings.SetAreDefaultContextMenusEnabled(false);
                    if let Ok(s3) = settings.cast::<ICoreWebView2Settings3>() {
                        let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
                    }
                }
            }
        });
    }
}

#[cfg(not(windows))]
fn disable_webview_chrome(_app: &AppHandle) {}

fn show_window(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.hidden.store(false, Ordering::SeqCst);
    let collapsed = state.collapsed.load(Ordering::SeqCst);
    if collapsed {
        // 트레이에서 복귀: 숨기기 전 상태(접힌 아이콘, 같은 자리) 그대로 다시 보인다.
        // 게임 안 방식이면 아는 게임 위치로 맞춰 둔다(이후 포그라운드 규칙은 루프가 관리).
        // 복귀 직후엔 포그라운드가 게임이 아니어도 보이도록 force_show 를 세운다
        // (게임이 한 번 맨 앞으로 오면 따라가기 루프가 해제).
        #[cfg(windows)]
        if is_inside_mode(&state) {
            state.force_show.store(true, Ordering::SeqCst);
            let game = *state.game_rect.lock().unwrap();
            if let (Some(w), Some(game)) = (app.get_webview_window(MAIN), game) {
                if let Some(target) = game_tile_target(app, game) {
                    set_tile_pos(app, &w, target);
                }
            }
        }
        if let Some(w) = app.get_webview_window(MAIN) {
            let _ = w.show();
            let _ = w.unminimize();
        }
    } else {
        expand_window(app);
        if let Some(w) = app.get_webview_window(MAIN) {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }
}

fn hide_window_handle(app: &AppHandle) {
    // 트레이로 숨김. 따라가기 루프가 다시 띄우지 않도록 hidden 을 세운다.
    app.state::<AppState>().hidden.store(true, Ordering::SeqCst);
    // 숨긴 창을 이벤트 훅이 계속 옮기지 않도록 즉시 끈다.
    #[cfg(windows)]
    follow::follow().set_enabled(false);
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

/// "게임 안" 방식인지. "게임 밖"(기존 v1)이면 false.
fn is_inside_mode(state: &AppState) -> bool {
    config::resolve_overlay_mode(&state.settings.lock().unwrap().overlay_mode) == config::MODE_INSIDE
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
        if matches!(outcome, tasklist::ReplaceOutcome::Replaced) {
            *state.tasks.lock().unwrap() = next.clone();
            state.settings.lock().unwrap().cached_list = Some(next);
        }
        outcome
    };
    match outcome {
        tasklist::ReplaceOutcome::Replaced => {
            persist(&state);
            let _ = app.emit("tasks-updated", snapshot(&state));
        }
        tasklist::ReplaceOutcome::Rejected(e) => {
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
    {
        use tauri_plugin_autostart::ManagerExt;
        let mgr = app.autolaunch();
        let res = if value { mgr.enable() } else { mgr.disable() };
        res.map_err(|e| e.to_string())?;
    }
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
fn set_tile_size(value: f64, app: AppHandle, state: tauri::State<AppState>) -> f64 {
    let v = config::clamp_tile_size(value);
    state.settings.lock().unwrap().tile_size = v;
    persist(&state);
    apply_tile_size(&app);
    v
}

#[tauri::command]
fn set_overlay_mode(value: String, app: AppHandle, state: tauri::State<AppState>) -> String {
    let v = if value == config::MODE_INSIDE {
        config::MODE_INSIDE
    } else {
        config::MODE_OUTSIDE
    };
    state.settings.lock().unwrap().overlay_mode = Some(v.to_string());
    // 게임 밖으로 바꾸면 추적 상태를 비운다(따라가기 루프도 즉시 쉰다).
    if v == config::MODE_OUTSIDE {
        *state.game_rect.lock().unwrap() = None;
    }
    state.force_show.store(false, Ordering::SeqCst);
    persist(&state);
    reposition_collapsed_for_mode(&app);
    v.to_string()
}

/// 접힌 아이콘 위치를 기본(왼쪽 가운데)으로 되돌린다.
/// 게임 안: 상대 위치(game_tile) 삭제 → 왼쪽 가운데로 재계산. 게임 밖: 화면 왼쪽 가운데로.
#[tauri::command]
fn reset_tile_pos(app: AppHandle, state: tauri::State<AppState>) {
    let inside = is_inside_mode(&state);
    {
        let mut s = state.settings.lock().unwrap();
        if inside {
            s.game_tile = None;
        } else {
            s.tile_pos = None;
        }
    }
    persist(&state);
    #[cfg(windows)]
    reset_tile_to_left_center(&app, inside);
}

/// reset_tile_pos 의 실제 재배치. 접힌 상태가 아니거나 숨김 중이면 위치만 저장하고 끝난다.
#[cfg(windows)]
fn reset_tile_to_left_center(app: &AppHandle, inside: bool) {
    let state = app.state::<AppState>();
    if inside {
        // game_tile 이 None 이므로 따라가기가 왼쪽 가운데 기본값을 다시 만든다.
        reposition_collapsed_for_mode(app);
        return;
    }
    let Some(w) = app.get_webview_window(MAIN) else { return };
    let Ok(Some(m)) = w.current_monitor().or_else(|_| w.primary_monitor()) else { return };
    let scale = m.scale_factor();
    let s = (state.settings.lock().unwrap().tile_size * scale).round() as i32;
    let margin = (TILE_MARGIN * scale).round() as i32;
    let (areas, aprimary) = collect_work_areas(&w);
    let area = areas.get(aprimary).copied().unwrap_or(Rect::new(0, 0, 1920, 1040));
    let base = geometry::tile_left_center(area, s, margin);
    let (monitors, primary) = collect_monitors(&w);
    let placed = geometry::clamp_tile_to_monitors(base, &monitors, primary);
    state.settings.lock().unwrap().tile_pos = Some(placed);
    state.bounds_dirty.store(true, Ordering::SeqCst);
    if state.collapsed.load(Ordering::SeqCst) && !state.hidden.load(Ordering::SeqCst) {
        let _ = w.set_size(PhysicalSize { width: s.max(1) as u32, height: s.max(1) as u32 });
        set_tile_pos(app, &w, placed);
    }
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
            let config_dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir());
            let config_path = config_dir.join("settings.json");

            let mut settings = config::load(&config_path);

            // 마지막으로 접힌 상태였으면 다음 실행에서도 접힌 아이콘으로 복원한다.
            let start_collapsed = settings.collapsed;

            // 서버 목록을 우선 쓰고(마지막 저장본), 없거나 깨졌으면 내장 default_tasks.json 으로.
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

            let version = app.package_info().version.to_string();

            // 조회 대상 게임 프로세스 이름. 디버그 빌드에서만 KK_GAME_PROC 로 바꿀 수 있다(개발용).
            #[allow(unused_mut)]
            let mut game_proc = DEFAULT_GAME_PROC.to_string();
            #[cfg(debug_assertions)]
            if let Ok(v) = std::env::var("KK_GAME_PROC") {
                let v = v.trim().to_lowercase();
                if !v.is_empty() {
                    game_proc = v;
                }
            }

            // 웹뷰가 get_state 를 부르기 전에 등록이 끝나 있어야 한다.
            app.manage(AppState {
                settings: Mutex::new(settings),
                tasks: Mutex::new(tasks),
                shops: Mutex::new(shop_data),
                shop_view: Mutex::new(None),
                box_view: Mutex::new(None),
                box_hide_gen: AtomicU64::new(0),
                config_path,
                version,
                bounds_dirty: AtomicBool::new(false),
                collapsed: AtomicBool::new(false),
                hidden: AtomicBool::new(false),
                force_show: AtomicBool::new(false),
                update_status: Mutex::new(UpdateStatus::Idle),
                changelog: Mutex::new(updater::embedded_changelog()),
                updating: AtomicBool::new(false),
                last_check_ms: AtomicU64::new(0),
                game_proc,
                game_rect: Mutex::new(None),
                tile_prog_pos: Mutex::new(None),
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

            disable_webview_chrome(&handle);

            remove_legacy_autostart();

            {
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
            }

            let show_i = MenuItem::with_id(app, "show", "보이기", true, None::<&str>)?;
            let hide_i = MenuItem::with_id(app, "hide", "숨기기", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "종료", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&show_i, &hide_i, &sep, &quit_i])?;
            let tray_tip = "깨비지지 오버레이";
            let _tray = TrayIconBuilder::with_id("main-tray")
                .icon(app.default_window_icon().unwrap().clone())
                .tooltip(tray_tip)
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

            #[cfg(windows)]
            start_game_follow(handle.clone());

            // 마지막 실행이 접힌 상태였으면 아이콘으로 접은 채 시작한다.
            if start_collapsed {
                let ch = handle.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(600));
                    collapse_window(&ch);
                });
            }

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
                    if state.collapsed.load(Ordering::SeqCst) {
                        // 접힌 아이콘 드래그는 Moved 로만 저장한다. 크기 변경(Resized, 예: 접기·슬라이더)은
                        // 위치를 아직 안 맞춘 시점에 오니 여기서 저장하면 엉뚱한 위치가 찍힌다.
                        #[cfg(windows)]
                        if matches!(event, WindowEvent::Moved(_)) {
                            let inside = is_inside_mode(state.inner());
                            handle_tile_moved(window, state.inner(), inside);
                        }
                        return;
                    }
                    if window.is_minimized().unwrap_or(false) {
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
            set_tile_size,
            set_overlay_mode,
            reset_tile_pos,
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
