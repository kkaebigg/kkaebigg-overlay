
mod alarm;
mod config;
mod customlist;
mod follow;
mod gametrack;
mod geometry;
mod schedule;
mod shops;
mod tasklist;
mod timesync;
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
const ALARM: &str = "alarm";
// 능력치 효율 탭에서 여는 깨비지지 전투력 환산 페이지(고정 URL, 일반 opener 아님).
const POWER_SITE_URL: &str = "https://kkaebigg.com/growth/combat-power/";
// 책갈피 탭이 왼쪽으로 튀어나올 투명 띠 폭(논리 px). 펼친 창은 이만큼 넓어지고,
// 보이는 패널은 v2 와 같은 자리·크기를 유지하도록 저장 위치를 한 번만 왼쪽으로 옮긴다.
const STRIP_LOGICAL: f64 = 24.0;
// 알람 점검 주기와 지난 알람 허용 창(절전 복귀 뒤 몰아치기 방지).
const ALARM_TICK_MS: u64 = 5_000;
const ALARM_TOL_SECS: i64 = 90;
// 능력치 효율 보관함(get/save_power_profile) 최대 바이트.
const MAX_POWER_PROFILE_BYTES: usize = 64 * 1024;
const SETTINGS_W: f64 = 680.0;
const SETTINGS_H: f64 = 460.0;
const UPDATE_CHECK_SECS: u64 = 6 * 3600;
const UPDATE_MIN_GAP_SECS: u64 = 10 * 60;
const SHOP_W_LOGICAL: f64 = 320.0;
const SHOP_GAP_LOGICAL: f64 = 8.0;
const BOX_W_LOGICAL: f64 = 300.0;
const BOX_GAP_LOGICAL: f64 = 6.0;
const BOX_H_DEFAULT_LOGICAL: f64 = 160.0;
const BOX_GRACE_MS: u64 = 250;
const SAVE_INTERVAL_MS: u64 = 800;
// 펼친 창 최소 크기(논리 px). 가로는 패널 최소 220 + 왼쪽 띠 28.
const MIN_SIZE: (f64, f64) = (220.0 + STRIP_LOGICAL, 320.0);
const TILE_MARGIN: f64 = 16.0;
// 위치 따라가기는 이벤트 훅(SetWinEventHook)이 즉시 처리하므로, 폴링은
// 포그라운드·최소화·게임 찾기(표시/숨김)용으로만 느리게 돈다.
const GAME_POLL_MS: u64 = 100;
const GAME_TILE_MARGIN: i32 = 16;
const DEFAULT_GAME_PROC: &str = "dokkaebi.exe";

struct AppState {
    settings: Mutex<Settings>,
    // 원격/기본에서 받은 날것 목록. 사용자 항목(custom)과 합치기 전. apply_remote 의 변경 판정은
    // 이 날것끼리 비교한다. 화면용(합친) 목록은 tasks 에 둔다.
    raw_tasks: Mutex<TaskList>,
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
    // 게임 안 방식에서 펼친 창의 게임 클라이언트 좌상단 기준 상대 오프셋(물리 px).
    // None 이면 다음 따라가기에서 현재 위치로 다시 정한다.
    expand_rel: Mutex<Option<(i32, i32)>>,
    // 접힌 아이콘 드래그 시작 때 now+2000 을 넣는다. 이 시각 전의 Moved 만 사용자 드래그로 저장한다.
    user_drag_until_ms: AtomicU64,
    // 알람 카탈로그(번들 고정).
    alarm_table: alarm::AlarmTable,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct AlarmPayload {
    title: String,
    voice: String,
    /// 선택한 목소리 "ruri"/"geonwoo". 프런트가 알맞은 음성 클립을 고른다.
    voice_name: String,
    lead: u32,
    /// 발생 시각 "HH:MM"(KST). 팝업 아랫줄 "…· 21:00" 에 쓴다.
    at: String,
    volume: f64,
    voice_on: bool,
    popup_on: bool,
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
    tile_opacity: f64,
    bookmark_tab: String,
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
    // 저장본을 복사해 락을 먼저 풀고 디스크에 쓴다. 설정 파일은 목록·상점본 캐시까지 담아
    // 200KB 가 넘어서, 락을 쥔 채 직렬화·쓰기를 하면 그동안 UI 스레드(Moved 처리 등)가 멈춘다.
    let snapshot = { state.settings.lock().unwrap().clone() };
    if let Err(e) = config::save(&state.config_path, &snapshot) {
        eprintln!("[overlay] 설정 저장 실패: {e}");
    }
}

/// 화면용 목록(tasks)을 날것(raw_tasks) + 사용자 항목(custom)으로 다시 만든다.
/// 락을 겹쳐 쥐지 않도록 각각 복사만 하고 합친 뒤 한 번에 넣는다.
fn rebuild_tasks(state: &AppState) {
    let raw = { state.raw_tasks.lock().unwrap().clone() };
    let custom = { state.settings.lock().unwrap().custom.clone() };
    let merged = customlist::merge(&raw, &custom);
    *state.tasks.lock().unwrap() = merged;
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
        tile_opacity: settings.tile_opacity,
        bookmark_tab: config::resolve_bookmark_tab(&settings.bookmark_tab),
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
    // 접히면 펼친 창용 오프셋은 의미가 없으니 비운다(다음 펼칠 때 다시 정함).
    *state.expand_rel.lock().unwrap() = None;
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
            let no_game = { state.game_rect.lock().unwrap().is_none() };
            if no_game {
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
            // 락을 먼저 풀고 모니터를 조회한다. 창 조회는 UI 스레드 왕복이라, 락을 쥔 채 부르면
            // UI 스레드가 같은 락을 기다릴 때 서로 막힌다.
            let known_game = { *state.game_rect.lock().unwrap() };
            let area = known_game.unwrap_or_else(|| {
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
    // 펼친 창의 상대 오프셋을 새로 정하도록 비운다(펼친 자리 기준으로 폴링이 다시 계산).
    *state.expand_rel.lock().unwrap() = None;
    // 훅을 잠깐 끈다. 게임 안 방식이면 따라가기 폴링이 곧바로 펼친 창용으로 다시 켠다.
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
        let game = { *state.game_rect.lock().unwrap() };
        if let Some(game) = game {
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
/// 접힌 아이콘은 상대 위치(창 안 clamp)로, 펼친 창은 상대 오프셋(clamp 없음)으로 게임 창을 따라 옮긴다.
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
                if !follow::our_is_visible() {
                    let _ = w.show();
                }
                // 접힌 아이콘·펼친 창 모두 게임 창을 따라간다. 이동은 Win32 SetWindowPos(follow)
                // 로 바로 처리해 Tauri set_position 지연을 피한다. 게임 창이 움직이는 동안엔
                // 이벤트 훅(follow)이 매 프레임 즉시 따라붙고, 여기 폴링은 스냅·활성화만 맡는다.
                // 창 크기·위치는 Win32 로 직접 읽어 UI 왕복 블로킹을 피한다.
                // 사용자가 우리 창을 끄는 중이면 위치에 손대지 않는다(놓으면 그 자리가 기준).
                if follow::user_moving() {
                    return;
                }
                // 게임 창이 움직이는 중엔 훅만 옮긴다. 여기서 읽은 game 은 이미 옛 위치라 뒤로 튄다.
                let hook_driving = follow::game_recently_moved(150);
                if collapsed {
                    if let Some(r) = follow::our_rect() {
                        let (tw, th) = (r.w.max(1), r.h.max(1));
                        let (rx, ry) = resolve_game_rel(app, game, tw, th);
                        let ff = follow::follow();
                        ff.set_expanded(false);
                        ff.set_params(rx, ry, tw);
                        ff.set_enabled(true);
                        let target = geometry::tile_follow(game, tw, th, rx, ry);
                        if !hook_driving {
                            follow::move_to(target);
                        }
                    }
                } else if let Some(r) = follow::our_rect() {
                    // 펼친 창: 게임 클라이언트 좌상단 기준 상대 오프셋을 유지한다.
                    // 오프셋은 처음 붙을 때(펼친 자리)로 정하고, 사용자가 끌면 Moved 핸들러가 갱신한다.
                    let (rx, ry) = {
                        let mut er = state.expand_rel.lock().unwrap();
                        *er.get_or_insert((r.x - game.x, r.y - game.y))
                    };
                    let ff = follow::follow();
                    ff.set_expanded(true);
                    ff.set_params(rx, ry, r.w);
                    ff.set_enabled(true);
                    // 숨김 복귀·게임 재등장 등으로 어긋났을 때만 오프셋대로 스냅(크기는 안 바뀜).
                    let target = geometry::expand_follow(game, rx, ry, r.w, r.h);
                    if !hook_driving && (r.x != target.x || r.y != target.y) {
                        follow::move_to(target);
                    }
                }
            } else {
                follow::follow().set_enabled(false);
                if follow::our_is_visible() {
                    let _ = w.hide();
                }
            }
        }
        gametrack::GameState::Minimized => {
            *state.game_rect.lock().unwrap() = None;
            follow::follow().set_enabled(false);
            if follow::our_is_visible() {
                let _ = w.hide();
            }
        }
        gametrack::GameState::NotFound => {
            // 게임을 못 찾으면 v1 과 동일: 창은 보이게 두되 위치는 건드리지 않는다.
            *state.game_rect.lock().unwrap() = None;
            state.force_show.store(false, Ordering::SeqCst);
            follow::follow().set_enabled(false);
            if !follow::our_is_visible() {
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
        let mut was_moving = false;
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
            // 워치독: 매 틱 실제 창 위치로 되맞춰, 유실·어긋남이 있어도 100ms 안에 따라잡는다.
            // 사용자가 아이콘을 끄는 중엔 위치 되맞춤을 쉰다(드래그와 맞붙지 않게).
            let moving = follow::user_moving();
            if was_moving && !moving && !state.collapsed.load(Ordering::SeqCst) {
                // 막 놓았다: 펼친 창은 지금 놓인 자리로 오프셋을 다시 잡는다.
                *state.expand_rel.lock().unwrap() = None;
            }
            was_moving = moving;
            let dragging =
                moving || now_ms() <= state.user_drag_until_ms.load(Ordering::SeqCst);
            follow::resync(!dragging);
            apply_game_follow(&app, gs);
        }
    });
}

/// 접힌 아이콘을 사용자가 드래그했을 때 위치를 저장한다.
/// 게임 안 방식이고 게임이 붙어 있으면 게임 창 안으로 clamp 하고 상대 위치(game_tile)를,
/// 그 밖(게임 밖 방식, 또는 게임 미발견)이면 화면 절대 위치(tile_pos)를 따로 저장한다.
/// 따라가기 루프/크기변경이 방금 옮긴 이동이면 아무것도 하지 않는다(무한 반복 방지).
#[cfg(windows)]
fn handle_tile_moved(window: &tauri::Window, state: &AppState, prog: bool) {
    // 따라가기(이벤트 훅/폴링)가 옮긴 이동이면 사용자 드래그가 아니므로 저장 안 함.
    if prog {
        return;
    }
    // fail-closed: start_drag 로 연 짧은 창 안의 Moved 만 사용자 드래그로 본다.
    // 2초 넘게 끌어도 저장되도록, 윈도우가 알려 주는 끄는 중 상태도 함께 본다.
    if now_ms() > state.user_drag_until_ms.load(Ordering::SeqCst) && !follow::user_moving() {
        return;
    }
    // 방식 판정(설정 락)은 여기서야 한다. 이 두 줄 위에서 하면 게임 드래그 때 쏟아지는
    // 모든 Moved 가 UI 스레드에서 설정 락을 잡아, 저장 스레드와 부딪힐 때마다 멈칫한다.
    let inside = is_inside_mode(state);
    let (Ok(pos), Ok(size)) = (window.outer_position(), window.outer_size()) else { return };
    let prog_pos = { *state.tile_prog_pos.lock().unwrap() };
    if let Some(p) = prog_pos {
        if p.x == pos.x && p.y == pos.y {
            return;
        }
    }
    let (tw, th) = (size.width as i32, size.height as i32);
    if inside {
        let game = { *state.game_rect.lock().unwrap() };
        if let Some(game) = game {
            // clamp 결과는 game_tile 에만 저장하고, 실제 재배치는 다음 훅/폴링에 맡긴다(증폭 제거).
            let clamped = geometry::tile_follow(game, tw, th, pos.x - game.x, pos.y - game.y);
            state.settings.lock().unwrap().game_tile = Some(config::GameTile {
                rel_x: clamped.x - game.x,
                rel_y: clamped.y - game.y,
            });
            state.bounds_dirty.store(true, Ordering::SeqCst);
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
    for label in [MAIN, SHOP, BOX, SETTINGS, ALARM] {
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

/// 창을 활성화(포커스 이동) 없이 보인다. WS_EX_NOACTIVATE 가 혹시 안 먹어도 show() 가
/// 포커스를 뺏지 않도록 SW_SHOWNA 로 직접 띄운다(게임에서 포커스가 튀지 않게).
#[cfg(windows)]
fn show_without_activate(window: &tauri::WebviewWindow) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNA};
    if let Ok(handle) = window.window_handle() {
        if let RawWindowHandle::Win32(h) = handle.as_raw() {
            unsafe {
                ShowWindow(h.hwnd.get() as HWND, SW_SHOWNA);
            }
            return;
        }
    }
    let _ = window.show();
}

#[cfg(not(windows))]
fn show_without_activate(window: &tauri::WebviewWindow) {
    let _ = window.show();
}

/// autostart 등록 이름은 productName 을 따르므로, 이름이 바뀌면 고아로 남는 옛 등록을 지운다.
#[cfg(windows)]
#[cfg_attr(feature = "v2test", allow(dead_code))]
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

/// 메인 창의 바깥 사각형에서 왼쪽 투명 띠(책갈피 탭)를 뺀, 눈에 보이는 패널 사각형(물리 px).
/// 상점·상자를 보이는 패널에 붙이는 데 쓴다.
fn visible_panel_rect(x: i32, y: i32, w: i32, h: i32, strip: i32) -> Rect {
    let s = strip.clamp(0, w.max(1) - 1);
    Rect::new(x + s, y, (w - s).max(1), h)
}

fn position_shop_window(app: &AppHandle) {
    let Some(main) = app.get_webview_window(MAIN) else { return };
    let Some(shop) = app.get_webview_window(SHOP) else { return };
    let (Ok(pos), Ok(size)) = (main.outer_position(), main.outer_size()) else { return };
    let scale = main
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    // 창 왼쪽 28px 는 책갈피 탭용 투명 띠다. 보이는 패널에 붙여야 하므로 그만큼 왼쪽을 덜어낸다.
    let strip = (STRIP_LOGICAL * scale).round() as i32;
    let main_rect = visible_panel_rect(pos.x, pos.y, size.width as i32, size.height as i32, strip);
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
    if noact {
        show_without_activate(&shop);
    } else {
        let _ = shop.show();
    }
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
    let scale = shop
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let strip = (STRIP_LOGICAL * scale).round() as i32;
    let main_rect = visible_panel_rect(mp.x, mp.y, ms.width as i32, ms.height as i32, strip);
    let shop_rect = Rect::new(sp.x, sp.y, ss.width as i32, ss.height as i32);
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
    show_without_activate(&boxw);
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
    // 변경 판정은 날것끼리 비교한다(합친 목록엔 사용자 항목이 섞여 항상 달라 보이므로).
    let outcome = {
        let current_raw = state.raw_tasks.lock().unwrap().clone();
        let (next_raw, outcome) = tasklist::replace_if_valid(current_raw, raw);
        if matches!(outcome, tasklist::ReplaceOutcome::Replaced) {
            *state.raw_tasks.lock().unwrap() = next_raw.clone();
            state.settings.lock().unwrap().cached_list = Some(next_raw);
        }
        outcome
    };
    match outcome {
        tasklist::ReplaceOutcome::Replaced => {
            // 새 날것 목록에 사용자 항목을 다시 합친다.
            rebuild_tasks(&state);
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

/// 고정 URL 을 기본 브라우저로 연다(일반 opener 아님).
#[cfg(windows)]
fn open_url(url: &str) {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let op: Vec<u16> = "open\0".encode_utf16().collect();
    let file: Vec<u16> = std::ffi::OsStr::new(url)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
fn open_url(_url: &str) {}

/// 알람 창을 주 모니터 작업영역 우측 하단에 둔다(물리 px, DPI 보정). 크기는 논리 px 로 받는다.
fn position_alarm_window(app: &AppHandle, w_logical: f64, h_logical: f64) {
    let Some(win) = app.get_webview_window(ALARM) else { return };
    let Ok(Some(m)) = win.primary_monitor() else { return };
    let a = m.work_area();
    let scale = m.scale_factor();
    let margin = (12.0 * scale).round() as i32;
    let area = Rect::new(a.position.x, a.position.y, a.size.width as i32, a.size.height as i32);
    let w = (w_logical.max(1.0) * scale).round() as i32;
    let h = (h_logical.max(1.0) * scale).round() as i32;
    let x = area.x + area.w - w - margin;
    let y = area.y + area.h - h - margin;
    let _ = win.set_size(PhysicalSize { width: w.max(1) as u32, height: h.max(1) as u32 });
    let _ = win.set_position(PhysicalPosition { x, y });
}

/// 알람 창을 보이되 포커스를 뺏지 않는다(항상 위, NOACTIVATE).
fn show_alarm_window(app: &AppHandle) {
    let Some(win) = app.get_webview_window(ALARM) else { return };
    let _ = win.set_always_on_top(true);
    if let Err(e) = apply_no_activate(&win, true) {
        eprintln!("[overlay] 알람 창 NOACTIVATE 적용 실패: {e}");
    }
    if !win.is_visible().unwrap_or(false) {
        position_alarm_window(app, 300.0, 120.0);
    }
    show_without_activate(&win);
    // show 뒤에도 NOACTIVATE 를 한 번 더 굳혀 둔다(일부 경로에서 show 가 스타일을 되돌릴 수 있음).
    let _ = apply_no_activate(&win, true);
}

/// occ_ts(KST 발생 시각 타임스탬프)를 "HH:MM" 로. 0 이하(미리 보기 등)면 빈 문자열.
fn hhmm_from_ts(ts: i64) -> String {
    use chrono::TimeZone;
    if ts <= 0 {
        return String::new();
    }
    match schedule::kst().timestamp_opt(ts, 0).single() {
        Some(dt) => dt.format("%H:%M").to_string(),
        None => String::new(),
    }
}

/// 한 건을 울린다(팝업/음성 켜짐에 따라 프런트가 카드·음성 처리).
fn fire_alarm(app: &AppHandle, f: &alarm::Fire, cfg: &config::AlarmSettings) {
    if !(cfg.popup || cfg.voice) {
        return;
    }
    let payload = AlarmPayload {
        title: f.title.clone(),
        voice: f.voice.clone(),
        voice_name: cfg.voice_name.clone(),
        lead: f.lead,
        at: hhmm_from_ts(f.occ_ts),
        volume: cfg.volume,
        voice_on: cfg.voice,
        popup_on: cfg.popup,
    };
    show_alarm_window(app);
    let _ = app.emit_to(ALARM, "alarm-fire", payload);
}

/// 시작 시 쓸 알람표. 보통은 번들 기본표. v2test 에서 KK_ALARM_TEST=1 이면 지금부터 가까운
/// 분 경계에 두 콘텐츠를 같은 시각으로 넣은 시험표를 써서, 실제 타이머 경로(due→fire_alarm)를
/// 창이 숨겨진 상태에서도 확인할 수 있게 한다.
fn startup_alarm_table() -> alarm::AlarmTable {
    #[cfg(feature = "v2test")]
    {
        if std::env::var("KK_ALARM_TEST").ok().as_deref() == Some("1") {
            use chrono::{Duration as CDur, Timelike};
            let now = schedule::now_kst();
            let base = now
                .with_second(0)
                .and_then(|d| d.with_nanosecond(0))
                .unwrap_or(now);
            let mut t = base + CDur::minutes(1);
            if t - now < CDur::seconds(8) {
                t = t + CDur::minutes(1);
            }
            eprintln!(
                "[overlay][v2test] 시험 알람표: 매일 {:02}:{:02} 두 건(필드 보스·차원 점령전)",
                t.hour(),
                t.minute()
            );
            return alarm::test_table_at(t.hour(), t.minute());
        }
    }
    alarm::embedded_table()
}

/// 알람 판정 스레드. 창이 숨겨져 있어도 서버 보정 시각으로 때를 판단한다.
fn start_alarm_loop(app: AppHandle) {
    std::thread::spawn(move || {
        let mut prev = schedule::now_kst().timestamp();
        loop {
            std::thread::sleep(Duration::from_millis(ALARM_TICK_MS));
            let now = schedule::now_kst();
            let state = app.state::<AppState>();
            // 설정은 락 안에서 복사만 하고(창 API 를 락 쥔 채 부르지 않음), 발화는 락 밖에서.
            let cfg = { state.settings.lock().unwrap().alarm.clone() };
            // 켜진 시점이 하나라도 있는 규칙이 있을 때만 판정.
            let any_on = match &cfg.rules {
                Some(m) => m.values().any(|v| !v.is_empty()),
                None => false,
            };
            if cfg.master && any_on && (cfg.popup || cfg.voice) {
                let fires = alarm::due(
                    &state.alarm_table.rules,
                    now,
                    prev,
                    ALARM_TOL_SECS,
                    |id| cfg.leads_for(id),
                );
                for f in &fires {
                    fire_alarm(&app, f, &cfg);
                }
            }
            prev = now.timestamp();
        }
    });
}

#[tauri::command]
fn get_state(state: tauri::State<AppState>) -> StatePayload {
    snapshot(&state)
}

/// 서버 시간 보정값(ms). 프런트는 now()=Date.now()+offset 으로 타이머를 계산한다.
#[tauri::command]
fn get_time_offset() -> i64 {
    schedule::offset_ms()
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
    // 알람 창은 설정과 무관하게 항상 위(show_alarm_window 에서 다시 true 로 둠).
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
fn set_visibility(id: String, value: bool, app: AppHandle, state: tauri::State<AppState>) {
    state.settings.lock().unwrap().visibility.insert(id, value);
    persist(&state);
    // 목록 편집(작업 C)에서 켜고 끄면 본체가 다시 그리도록 알린다.
    let _ = app.emit("tasks-updated", snapshot(&state));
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
    // 방식이 바뀌면 펼친 창 오프셋을 새로 정하게 비운다.
    *state.expand_rel.lock().unwrap() = None;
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
fn start_drag(app: AppHandle, state: tauri::State<AppState>) {
    // 사용자 드래그 시작 — 이 창(2초) 안의 Moved 만 위치 저장으로 받는다.
    state
        .user_drag_until_ms
        .store(now_ms() + 2000, Ordering::SeqCst);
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

fn emit_tile_opacity(app: &AppHandle, v: f64) {
    let _ = app.emit_to(MAIN, "tile-opacity", v);
}

#[tauri::command]
fn set_tile_opacity(value: f64, app: AppHandle, state: tauri::State<AppState>) -> f64 {
    let v = config::clamp_tile_opacity(value);
    state.settings.lock().unwrap().tile_opacity = v;
    persist(&state);
    emit_tile_opacity(&app, v);
    v
}

#[tauri::command]
fn preview_tile_opacity(value: f64, app: AppHandle) {
    emit_tile_opacity(&app, config::clamp_tile_opacity(value));
}

#[tauri::command]
fn set_bookmark_tab(value: String, state: tauri::State<AppState>) -> String {
    let v = config::resolve_bookmark_tab(&value);
    state.settings.lock().unwrap().bookmark_tab = v.clone();
    persist(&state);
    v
}

#[tauri::command]
fn get_alarm_config(state: tauri::State<AppState>) -> config::AlarmSettings {
    state.settings.lock().unwrap().alarm.clone()
}

#[tauri::command]
fn get_alarm_contents(state: tauri::State<AppState>) -> Vec<alarm::Content> {
    state.alarm_table.contents.clone()
}

/// 설정 화면 알람 표의 줄 메타(규칙별). 내장 표 기준(시험표가 아니라 실제 다섯 줄).
#[derive(serde::Serialize, Clone)]
struct AlarmRuleView {
    id: String,
    title: String,
    voice: String,
    days: Vec<u32>,
    hour: u32,
    min: u32,
}

#[tauri::command]
fn get_alarm_rules() -> Vec<AlarmRuleView> {
    alarm::embedded_table()
        .rules
        .into_iter()
        .map(|r| AlarmRuleView {
            id: r.id,
            title: r.title,
            voice: r.voice,
            days: r.days,
            hour: r.hour,
            min: r.min,
        })
        .collect()
}

#[tauri::command]
fn set_alarm_config(
    cfg: config::AlarmSettings,
    state: tauri::State<AppState>,
) -> config::AlarmSettings {
    let norm = cfg.normalized();
    state.settings.lock().unwrap().alarm = norm.clone();
    persist(&state);
    norm
}

#[tauri::command]
fn preview_alarm(app: AppHandle, state: tauri::State<AppState>) {
    let cfg = { state.settings.lock().unwrap().alarm.clone() };
    // 미리 보기는 전체/콘텐츠 토글과 무관하게 지금 음량으로 팝업+음성 경로를 그대로 보여 준다.
    let preview = config::AlarmSettings { popup: true, voice: true, ..cfg };
    // 미리 보기는 오늘 21:00 발생 기준으로 보여 준다("5분 뒤 시작 · 21:00").
    let occ_ts = {
        use chrono::TimeZone;
        let today = schedule::now_kst().date_naive();
        let naive = today.and_hms_opt(21, 0, 0).expect("21:00 유효");
        schedule::kst()
            .from_local_datetime(&naive)
            .single()
            .map(|dt| dt.timestamp())
            .unwrap_or(0)
    };
    let f = alarm::Fire {
        content: "fieldboss".into(),
        title: "필드 보스 · 산군대호".into(),
        voice: "필드 보스 산군대호".into(),
        lead: 5,
        occ_ts,
    };
    fire_alarm(&app, &f, &preview);
}

#[tauri::command]
fn alarm_resize(w: f64, h: f64, app: AppHandle) {
    position_alarm_window(&app, w, h);
}

#[tauri::command]
fn close_alarm(app: AppHandle) {
    if let Some(win) = app.get_webview_window(ALARM) {
        let _ = win.hide();
    }
}

#[tauri::command]
fn get_power_profile(state: tauri::State<AppState>) -> Option<serde_json::Value> {
    state.settings.lock().unwrap().power_profile.clone()
}

#[tauri::command]
fn save_power_profile(
    profile: serde_json::Value,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    if !profile.is_object() {
        return Err("객체가 아님".into());
    }
    let bytes = serde_json::to_vec(&profile).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_POWER_PROFILE_BYTES {
        return Err("보관 한도 초과".into());
    }
    state.settings.lock().unwrap().power_profile = Some(profile);
    persist(&state);
    Ok(())
}

#[tauri::command]
fn open_site_power() {
    open_url(POWER_SITE_URL);
}

/// 능력치 탭이 활성인 동안은 숫자 입력을 받을 수 있도록 메인 창의 NOACTIVATE 를 잠시 끈다.
/// 탭을 떠나면 저장된 「클릭해도 포커스 안 뺏기」 설정대로 되돌린다(설정값 자체는 바꾸지 않음).
#[tauri::command]
fn set_power_focus(active: bool, app: AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    let saved = { state.settings.lock().unwrap().no_activate };
    if let Some(w) = app.get_webview_window(MAIN) {
        apply_no_activate(&w, if active { false } else { saved })?;
    }
    Ok(())
}

#[tauri::command]
fn save_custom_item(
    item: customlist::CustomItem,
    app: AppHandle,
    state: tauri::State<AppState>,
) -> Result<customlist::CustomItem, String> {
    let saved = {
        let mut s = state.settings.lock().unwrap();
        customlist::upsert(&mut s.custom, item)?
    };
    rebuild_tasks(&state);
    persist(&state);
    let _ = app.emit("tasks-updated", snapshot(&state));
    Ok(saved)
}

#[tauri::command]
fn delete_custom_item(id: String, app: AppHandle, state: tauri::State<AppState>) {
    {
        let mut s = state.settings.lock().unwrap();
        customlist::delete(&mut s.custom, &id);
        // 지운 항목의 체크·표시 상태도 함께 정리한다.
        s.checks.remove(&id);
        s.visibility.remove(&id);
    }
    rebuild_tasks(&state);
    persist(&state);
    let _ = app.emit("tasks-updated", snapshot(&state));
}

/// 기본 항목의 숨김/보임 조정만 되돌린다(사용자 "u-" 항목은 그대로). default_hidden 항목은 다시 숨는다.
#[tauri::command]
fn restore_default_items(app: AppHandle, state: tauri::State<AppState>) {
    {
        let mut s = state.settings.lock().unwrap();
        s.visibility.retain(|id, _| id.starts_with(customlist::CUSTOM_ID_PREFIX));
    }
    persist(&state);
    let _ = app.emit("tasks-updated", snapshot(&state));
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
    let builder = tauri::Builder::default();
    // v2test 빌드는 정식 인스턴스(같은 identifier·productName)를 건드리지 않도록
    // 단일 인스턴스·자동시작 플러그인을 넣지 않는다.
    #[cfg(not(feature = "v2test"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
        show_window(app);
    }));
    let builder = builder.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state() == ShortcutState::Pressed {
                    toggle_window(app);
                }
            })
            .build(),
    );
    #[cfg(not(feature = "v2test"))]
    let builder = builder.plugin(tauri_plugin_autostart::init(
        tauri_plugin_autostart::MacosLauncher::LaunchAgent,
        None,
    ));
    builder
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let handle = app.handle().clone();
            let config_dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir());
            // 정식 빌드: app_config_dir/settings.json.
            // v2test 빌드: 설정을 app_config_dir/v2test 로 분리(정식 설정과 격리).
            //   KK_CONFIG_DIR 로 경로를 통째로 덮어쓸 수 있다(스트레스 테스트용 임시 폴더).
            #[cfg(not(feature = "v2test"))]
            let config_path = config_dir.join("settings.json");
            #[cfg(feature = "v2test")]
            let config_path = std::env::var("KK_CONFIG_DIR")
                .ok()
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| config_dir.join("v2test"))
                .join("settings.json");

            let mut settings = config::load(&config_path);

            // 알람 규칙별 시점 이행: rules 가 없으면(옛 설정·새 설치) 실제 알람표의 줄 정의로
            // contents+leads 에서 한 번 옮긴다(이행 후 저장). 시험표가 아니라 내장 표 기준.
            {
                let defs: Vec<(String, String)> = alarm::embedded_table()
                    .rules
                    .iter()
                    .map(|r| (r.id.clone(), r.content.clone()))
                    .collect();
                if settings.alarm.rules.is_none() {
                    settings.alarm.migrate_rules(&defs);
                    let _ = config::save(&config_path, &settings);
                }
            }

            // 마지막으로 접힌 상태였으면 다음 실행에서도 접힌 아이콘으로 복원한다.
            let start_collapsed = settings.collapsed;

            // 서버 목록을 우선 쓰고(마지막 저장본), 없거나 깨졌으면 내장 default_tasks.json 으로.
            // 이건 날것(raw) 목록이고, 화면용 tasks 는 사용자 항목(custom)을 합쳐 만든다.
            let raw_tasks = match settings.cached_list.clone() {
                Some(list) if tasklist::validate(&list).is_ok() => list,
                _ => bundled_tasks(),
            };
            // 합치기는 checks.retain 보다 먼저 — 사용자 항목의 체크가 살아남도록.
            let tasks = customlist::merge(&raw_tasks, &settings.custom);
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
            // v2test 빌드(릴리스)에서는 KK_GAME_EXE 로 대상 프로세스명을 바꿔 더미 창으로 시험한다.
            #[cfg(feature = "v2test")]
            if let Ok(v) = std::env::var("KK_GAME_EXE") {
                let v = v.trim().to_lowercase();
                if !v.is_empty() {
                    game_proc = v;
                }
            }

            // 웹뷰가 get_state 를 부르기 전에 등록이 끝나 있어야 한다.
            app.manage(AppState {
                settings: Mutex::new(settings),
                raw_tasks: Mutex::new(raw_tasks),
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
                expand_rel: Mutex::new(None),
                user_drag_until_ms: AtomicU64::new(0),
                alarm_table: startup_alarm_table(),
            });
            let state = app.state::<AppState>();

            if let Some(w) = app.get_webview_window(MAIN) {
                let (monitors, primary) = collect_monitors(&w);
                let scale = w.scale_factor().unwrap_or(1.0);
                // 책갈피 왼쪽 띠 폭(물리 px). v3 에서 펼친 창이 이만큼 넓어진다.
                let strip_phys = (STRIP_LOGICAL * scale).round() as i32;
                let bounds = {
                    let mut s = state.settings.lock().unwrap();
                    // v2 → v3 이행: 저장된 펼침 위치를 왼쪽으로 띠 폭만큼 넓혀, 보이는 패널이
                    // 같은 자리·크기를 유지하게 한다. 딱 한 번만.
                    let migrate = !s.bookmark_migrated;
                    let b = match s.bounds {
                        Some(saved) => {
                            let saved = if migrate {
                                Rect::new(saved.x - strip_phys, saved.y, saved.w + strip_phys, saved.h)
                            } else {
                                saved
                            };
                            geometry::correct_bounds(saved, &monitors, primary)
                        }
                        None => {
                            // 새 설치: 13줄이 보이는 기본 높이를 작업영역 안에서 정해 좌상단에 둔다.
                            let m = monitors.get(primary).copied().unwrap_or(Rect::new(0, 0, 1920, 1040));
                            let (areas, aprimary) = collect_work_areas(&w);
                            let work = areas
                                .get(aprimary)
                                .copied()
                                .unwrap_or(Rect::new(m.x, m.y, m.w, (m.h - TASKBAR_INSET).max(320)));
                            let h = geometry::default_main_height_phys(work.h, scale);
                            let wpx = (geometry::DEFAULT_MAIN_W as f64 * scale).round() as i32 + strip_phys;
                            Rect::new(work.x, work.y, wpx, h)
                        }
                    };
                    s.bookmark_migrated = true;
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

            // 자동시작 레지스트리 정리·동기화는 정식 빌드만(v2test 가 정식 등록을 지우지 않게).
            #[cfg(not(feature = "v2test"))]
            remove_legacy_autostart();

            {
                #[cfg(not(feature = "v2test"))]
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
            timesync::start_time_sync(handle.clone());
            start_alarm_loop(handle.clone());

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
            if window.label() == ALARM {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    if let Some(win) = window.app_handle().get_webview_window(ALARM) {
                        let _ = win.hide();
                    }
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
                    // Moved 맨 앞: inflight 를 풀고 밀린 목표를 한 번 더 따라잡는다(접힘·펼침 공통).
                    // prog=이 이동이 우리가 보낸 것인지(사용자 드래그 구분용).
                    #[cfg(windows)]
                    let prog = if let WindowEvent::Moved(p) = event {
                        follow::on_moved_applied(p.x, p.y)
                    } else {
                        false
                    };
                    #[cfg(not(windows))]
                    let prog = false;
                    if state.collapsed.load(Ordering::SeqCst) {
                        // 접힌 아이콘 드래그는 Moved 로만 저장한다. 크기 변경(Resized, 예: 접기·슬라이더)은
                        // 위치를 아직 안 맞춘 시점에 오니 여기서 저장하면 엉뚱한 위치가 찍힌다.
                        #[cfg(windows)]
                        if matches!(event, WindowEvent::Moved(_)) {
                            handle_tile_moved(window, state.inner(), prog);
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
                        // 게임 안 방식에서 펼친 창을 사용자가 끌면 새 오프셋을 기준으로 삼는다.
                        // 따라가기가 옮긴 이동(prog)과 게임이 움직이는 중(훅이 폴링과 다른 목표로
                        // 이동시켜 prog 가 어긋날 수 있다)엔 갱신하지 않는다 — 게임이 멈춘 뒤 사용자 드래그만 반영.
                        #[cfg(windows)]
                        if matches!(event, WindowEvent::Moved(_))
                            && is_inside_mode(state.inner())
                            && !prog
                            && (follow::user_moving() || !follow::game_recently_moved(300))
                        {
                            let game = { *state.game_rect.lock().unwrap() };
                            if let Some(game) = game {
                                let rel = (pos.x - game.x, pos.y - game.y);
                                *state.expand_rel.lock().unwrap() = Some(rel);
                                follow::follow().set_params(rel.0, rel.1, size.width as i32);
                            }
                        }
                    }
                    // 따라가기(prog) 이동마다 상점/상자 창을 다시 배치하면 2차 증폭이 된다.
                    // 사용자 드래그·크기변경일 때만 맞춘다(폴링이 어긋남을 주기적으로 보정).
                    if !prog {
                        reposition_shop_if_open(app);
                    }
                }
                _ => {}
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            get_time_offset,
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
            set_tile_opacity,
            preview_tile_opacity,
            set_bookmark_tab,
            get_alarm_config,
            get_alarm_contents,
            get_alarm_rules,
            set_alarm_config,
            preview_alarm,
            alarm_resize,
            close_alarm,
            get_power_profile,
            save_power_profile,
            open_site_power,
            set_power_focus,
            save_custom_item,
            delete_custom_item,
            restore_default_items,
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
