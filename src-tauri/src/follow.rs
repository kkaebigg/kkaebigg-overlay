// 게임 창 움직임을 SetWinEventHook 으로 즉시 받아, 접힌 아이콘을 Win32 SetWindowPos 로 바로 옮긴다.
// Tauri set_position(이벤트 루프 경유) 을 거치지 않아 지연이 거의 없다.
// 게임 창은 위치만 읽고(계층·소유자·부모를 건드리지 않음), 우리 창만 움직인다.
// OUTOFCONTEXT 훅이라 게임 프로세스에 DLL 을 로드하지 않는다.
//
// 고빈도 이동(게임 드래그)에서 UI 스레드가 밀리지 않도록 이동 명령을 합친다:
// 한 번에 하나(inflight)만 보내고, 그 사이 들어온 목표는 want 에만 쌓아 두었다가
// 이동이 반영된 Moved 에서 한 번만 따라잡는다.
//
// 따라잡기 SetWindowPos 는 반드시 훅 스레드에서 보낸다. 창을 가진 UI(메인) 스레드에서 부르면
// SWP_ASYNCWINDOWPOS 와 무관하게 동기로 처리돼 WM_WINDOWPOSCHANGED→Moved 가 그 자리에서 또
// 생기고, tao 는 핸들러 안에서 생긴 이벤트를 버퍼에 담았다가 곧바로 이어서 돌린다
// (dispatch_buffered_events 루프). 게임이 계속 움직이는 동안 이 되먹임이 끊기지 않아
// GetMessage 로 못 돌아가고 "응답 없음"이 된다.
#![cfg(windows)]

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetGUIThreadInfo, GetMessageW, GetWindowRect, GetWindowThreadProcessId,
    IsWindowVisible, PostThreadMessageW, SetWindowPos, TranslateMessage,
    EVENT_OBJECT_LOCATIONCHANGE, GUITHREADINFO, GUI_INMOVESIZE, MSG, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
    WM_APP,
};

use crate::gametrack;
use crate::geometry::{self, Rect};

// OBJID_WINDOW = 0: 창 자체(자식 컨트롤이 아닌)의 위치 변경만 처리한다.
const OBJID_WINDOW_I32: i32 = 0;
// 훅 스레드에 게임 pid 를 알리는 사용자 메시지(0=위치 훅 해제).
const WM_SET_GAME: u32 = WM_APP + 7;
// 훅 스레드에 "밀린 목표(want)를 지금 보내라"고 부탁하는 메시지(UI 스레드가 보낸다).
const WM_CATCHUP: u32 = WM_APP + 8;

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn pack(x: i32, y: i32) -> u64 {
    ((x as u32 as u64) << 32) | (y as u32 as u64)
}
fn unpack(v: u64) -> (i32, i32) {
    ((v >> 32) as u32 as i32, (v & 0xffff_ffff) as u32 as i32)
}

/// 따라가기 공유 상태. 메인 스레드가 갱신하고 훅 콜백(별 스레드)이 읽는다.
pub struct Follow {
    our_hwnd: AtomicIsize,
    game_hwnd: AtomicIsize,
    rel_x: AtomicI32,
    rel_y: AtomicI32,
    size: AtomicI32,
    // inside + visible + !hidden 일 때만 이벤트에 맞춰 이동한다.
    enabled: AtomicBool,
    // true=펼친 창(상대 오프셋 그대로), false=접힌 아이콘(창 안으로 clamp).
    expanded: AtomicBool,
    hook_tid: AtomicU32,
    // 마지막으로 SetWindowPos 로 보낸 위치(packed). Moved 가 이 값과 같으면 우리가 옮긴 것.
    last_cmd: AtomicU64,
    // 가장 최근 목표(packed). inflight 동안엔 여기만 갱신하고 실제 이동은 미룬다.
    want: AtomicU64,
    // SetWindowPos 를 보내고 그 Moved 를 아직 못 받은 상태.
    inflight: AtomicBool,
    // 게임 창이 마지막으로 움직인 시각(ms). 펼친 창 rel 갱신을 게임이 멈춘 뒤로만 허용하는 데 쓴다.
    last_game_move_ms: AtomicU64,
}

static FOLLOW: OnceLock<Follow> = OnceLock::new();

pub fn follow() -> &'static Follow {
    FOLLOW.get_or_init(|| Follow {
        our_hwnd: AtomicIsize::new(0),
        game_hwnd: AtomicIsize::new(0),
        rel_x: AtomicI32::new(0),
        rel_y: AtomicI32::new(0),
        size: AtomicI32::new(64),
        enabled: AtomicBool::new(false),
        expanded: AtomicBool::new(false),
        hook_tid: AtomicU32::new(0),
        last_cmd: AtomicU64::new(u64::MAX),
        want: AtomicU64::new(u64::MAX),
        inflight: AtomicBool::new(false),
        last_game_move_ms: AtomicU64::new(0),
    })
}

impl Follow {
    pub fn set_our_hwnd(&self, hwnd: isize) {
        self.our_hwnd.store(hwnd, Ordering::SeqCst);
    }
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }
    pub fn set_expanded(&self, on: bool) {
        self.expanded.store(on, Ordering::SeqCst);
    }
    pub fn set_params(&self, rel_x: i32, rel_y: i32, size: i32) {
        self.rel_x.store(rel_x, Ordering::SeqCst);
        self.rel_y.store(rel_y, Ordering::SeqCst);
        self.size.store(size.max(1), Ordering::SeqCst);
    }
    pub fn set_game_hwnd(&self, hwnd: isize) {
        self.game_hwnd.store(hwnd, Ordering::SeqCst);
    }
}

/// 우리 창이 보이는지(IsWindowVisible 직접 조회). 폴링이 UI 왕복으로 막히지 않게 한다.
pub fn our_is_visible() -> bool {
    let our = follow().our_hwnd.load(Ordering::SeqCst);
    if our == 0 {
        return false;
    }
    unsafe { IsWindowVisible(our as HWND) != 0 }
}

/// 우리 창의 바깥 사각형(GetWindowRect 직접 조회, 물리 px). 폴링용.
pub fn our_rect() -> Option<Rect> {
    let our = follow().our_hwnd.load(Ordering::SeqCst);
    if our == 0 {
        return None;
    }
    unsafe {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(our as HWND, &mut r) == 0 {
            return None;
        }
        Some(Rect::new(
            r.left,
            r.top,
            (r.right - r.left).max(0),
            (r.bottom - r.top).max(0),
        ))
    }
}

/// 사용자가 우리 창을 마우스로 끌거나 크기를 바꾸는 중인지(윈도우의 이동·크기조절 상태 조회).
/// 이 동안 따라가기가 창을 옮기면 마우스와 맞붙어 창이 옛 자리로 튀며 깜빡인다.
pub fn user_moving() -> bool {
    let our = follow().our_hwnd.load(Ordering::SeqCst);
    if our == 0 {
        return false;
    }
    unsafe {
        let tid = GetWindowThreadProcessId(our as HWND, std::ptr::null_mut());
        if tid == 0 {
            return false;
        }
        let mut info: GUITHREADINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<GUITHREADINFO>() as u32;
        GetGUIThreadInfo(tid, &mut info) != 0
            && info.flags & GUI_INMOVESIZE != 0
            && info.hwndMoveSize as isize == our
    }
}

unsafe fn set_window_pos(our: HWND, x: i32, y: i32) {
    SetWindowPos(
        our,
        std::ptr::null_mut(),
        x,
        y,
        0,
        0,
        SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
    );
}

/// 접힌/펼친 창을 지정 위치로 옮긴다. 이미 보낸 위치면 생략, inflight 면 목표만 갱신한다.
/// 훅 스레드·폴링 스레드에서 부른다(창을 가진 UI 스레드가 아니라 SetWindowPos 가 큐에 올라간다).
pub fn move_to(target: Rect) {
    follow()
        .want
        .store(pack(target.x, target.y), Ordering::SeqCst);
    send_pending();
}

/// 아직 안 보낸 목표(want != last_cmd)가 있으면 한 번만 보낸다(동시에 하나=inflight).
/// Moved 핸들러(UI 스레드) 안에서는 절대 부르지 않는다 — 파일 머리 주석의 되먹임 참고.
fn send_pending() {
    let f = follow();
    let our = f.our_hwnd.load(Ordering::SeqCst);
    if our == 0 {
        return;
    }
    let want = f.want.load(Ordering::SeqCst);
    if f.last_cmd.load(Ordering::SeqCst) == want || user_moving() {
        return;
    }
    if f.inflight.swap(true, Ordering::SeqCst) {
        return; // 이미 하나 보냈다 — 목표(want)만 둔 채 Moved 때 따라잡는다.
    }
    f.last_cmd.store(want, Ordering::SeqCst);
    let (x, y) = unpack(want);
    unsafe { set_window_pos(our as HWND, x, y) };
}

/// Moved 핸들러 맨 앞에서 호출. 방금 이동이 반영됐으니 inflight 를 풀고,
/// 그 사이 목표가 더 움직였으면(want!=last_cmd) 훅 스레드에 따라잡기를 부탁한다.
/// 여기서 직접 SetWindowPos 를 부르면 UI 스레드가 메시지 펌프로 못 돌아간다(파일 머리 주석).
/// 반환값: 이 Moved 가 우리가 보낸 이동이면 true.
pub fn on_moved_applied(x: i32, y: i32) -> bool {
    let f = follow();
    let packed = pack(x, y);
    if user_moving() {
        // 사용자가 끄는 중: 지금 자리를 새 기준으로 삼아, 놓은 뒤 옛 목표로 되돌아가지 않게 한다.
        f.want.store(packed, Ordering::SeqCst);
        f.last_cmd.store(packed, Ordering::SeqCst);
        f.inflight.store(false, Ordering::SeqCst);
        return false;
    }
    let was_prog =
        f.last_cmd.load(Ordering::SeqCst) == packed || f.want.load(Ordering::SeqCst) == packed;
    f.inflight.store(false, Ordering::SeqCst);
    if f.want.load(Ordering::SeqCst) != f.last_cmd.load(Ordering::SeqCst) {
        let tid = f.hook_tid.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                PostThreadMessageW(tid, WM_CATCHUP, 0, 0);
            }
        }
    }
    was_prog
}

/// 워치독(폴링에서 호출): 보낸 이동이 유실되거나 창이 다른 경로로 움직여 상태가 어긋난 걸
/// 실제 창 위치 기준으로 되맞춘다. inflight 를 풀고 last_cmd 를 지금 위치로 맞춰 두면,
/// 바로 뒤이어 오는 move_to 가 "이미 그 자리로 보냄"으로 잘못 넘어가지 않는다.
/// `fix_pos` 가 false 면 inflight 만 푼다(사용자가 아이콘을 끄는 중 — 위치를 되맞추면
/// 드래그와 맞붙어 아이콘이 끌려가지 않는다).
pub fn resync(fix_pos: bool) {
    let f = follow();
    f.inflight.store(false, Ordering::SeqCst);
    if !fix_pos {
        return;
    }
    if let Some(r) = our_rect() {
        f.last_cmd.store(pack(r.x, r.y), Ordering::SeqCst);
    }
}

/// 게임 창이 최근 window_ms 안에 움직였는지. 펼친 창이 따라가는 중엔 rel 을 갱신하지 않으려는 용도.
pub fn game_recently_moved(window_ms: u64) -> bool {
    let last = follow().last_game_move_ms.load(Ordering::SeqCst);
    last != 0 && now_ms().saturating_sub(last) < window_ms
}

/// 게임 pid 를 훅 스레드에 알려 위치 훅을 (재)설치하게 한다. 0 이면 해제.
pub fn set_game_pid(pid: u32) {
    let tid = follow().hook_tid.load(Ordering::SeqCst);
    if tid != 0 {
        unsafe {
            PostThreadMessageW(tid, WM_SET_GAME, pid as usize, 0);
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if event != EVENT_OBJECT_LOCATIONCHANGE || id_object != OBJID_WINDOW_I32 {
        return;
    }
    let f = follow();
    let game = f.game_hwnd.load(Ordering::SeqCst);
    if game == 0 || hwnd as isize != game || !f.enabled.load(Ordering::SeqCst) {
        return;
    }
    f.last_game_move_ms.store(now_ms(), Ordering::SeqCst);
    if let Some(client) = gametrack::client_rect_of(hwnd) {
        let (rx, ry) = (f.rel_x.load(Ordering::SeqCst), f.rel_y.load(Ordering::SeqCst));
        let t = if f.expanded.load(Ordering::SeqCst) {
            // 펼친 창: 상대 오프셋만 더해 같은 델타로 이동(크기·클램프는 move_to 가 유지/생략).
            geometry::expand_follow(client, rx, ry, 0, 0)
        } else {
            let size = f.size.load(Ordering::SeqCst).max(1);
            geometry::tile_follow(client, size, size, rx, ry)
        };
        move_to(t);
    }
}

/// 메시지 루프 전용 스레드를 띄운다. 게임 pid 가 설정되면 그 pid 로만 위치 훅을 건다.
/// 이벤트가 없으면 GetMessageW 에서 블록해 CPU 0.
pub fn start_thread() {
    std::thread::spawn(|| unsafe {
        let f = follow();
        f.hook_tid.store(GetCurrentThreadId(), Ordering::SeqCst);
        let mut loc_hook: HWINEVENTHOOK = std::ptr::null_mut();
        let mut cur_pid: u32 = 0;
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            // UI 스레드가 부탁한 따라잡기: 밀린 목표를 여기(훅 스레드)서 보낸다.
            if msg.hwnd.is_null() && msg.message == WM_CATCHUP {
                send_pending();
                continue;
            }
            // PostThreadMessage 로 온 게임 pid 변경 처리(hwnd 가 null 인 스레드 메시지).
            if msg.hwnd.is_null() && msg.message == WM_SET_GAME {
                let pid = msg.wParam as u32;
                if pid != cur_pid {
                    if !loc_hook.is_null() {
                        UnhookWinEvent(loc_hook);
                        loc_hook = std::ptr::null_mut();
                    }
                    cur_pid = pid;
                    if pid != 0 {
                        loc_hook = SetWinEventHook(
                            EVENT_OBJECT_LOCATIONCHANGE,
                            EVENT_OBJECT_LOCATIONCHANGE,
                            std::ptr::null_mut(),
                            Some(win_event_proc),
                            pid,
                            0,
                            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                        );
                    }
                }
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !loc_hook.is_null() {
            UnhookWinEvent(loc_hook);
        }
    });
}
