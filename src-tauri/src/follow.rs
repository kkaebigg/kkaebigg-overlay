// 게임 창 움직임을 SetWinEventHook 으로 즉시 받아, 접힌 아이콘을 Win32 SetWindowPos 로 바로 옮긴다.
// Tauri set_position(이벤트 루프 경유) 을 거치지 않아 지연이 거의 없다.
// 게임 창은 위치만 읽고(계층·소유자·부모를 건드리지 않음), 우리 창만 움직인다.
// OUTOFCONTEXT 훅이라 게임 프로세스에 DLL 을 로드하지 않는다.
#![cfg(windows)]

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowPos, TranslateMessage,
    EVENT_OBJECT_LOCATIONCHANGE, MSG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_APP,
};

use crate::gametrack;
use crate::geometry::{self, Rect};

// OBJID_WINDOW = 0: 창 자체(자식 컨트롤이 아닌)의 위치 변경만 처리한다.
const OBJID_WINDOW_I32: i32 = 0;
// 훅 스레드에 게임 pid 를 알리는 사용자 메시지(0=위치 훅 해제).
const WM_SET_GAME: u32 = WM_APP + 7;
// 프로그램적 이동으로 기록한 위치를 '사용자 드래그 아님'으로 보는 유효 시간.
const PROG_TTL_MS: u128 = 400;

/// 따라가기 공유 상태. 메인 스레드가 갱신하고 훅 콜백(별 스레드)이 읽는다.
pub struct Follow {
    our_hwnd: AtomicIsize,
    game_hwnd: AtomicIsize,
    rel_x: AtomicI32,
    rel_y: AtomicI32,
    size: AtomicI32,
    // inside + collapsed + visible + !hidden 일 때만 이벤트에 맞춰 이동한다.
    enabled: AtomicBool,
    hook_tid: AtomicU32,
    // 우리가 방금 옮긴 위치들(사용자 드래그와 구분해 저장하지 않도록).
    prog: Mutex<Vec<(i32, i32, Instant)>>,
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
        hook_tid: AtomicU32::new(0),
        prog: Mutex::new(Vec::new()),
    })
}

impl Follow {
    pub fn set_our_hwnd(&self, hwnd: isize) {
        self.our_hwnd.store(hwnd, Ordering::SeqCst);
    }
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::SeqCst);
    }
    pub fn set_params(&self, rel_x: i32, rel_y: i32, size: i32) {
        self.rel_x.store(rel_x, Ordering::SeqCst);
        self.rel_y.store(rel_y, Ordering::SeqCst);
        self.size.store(size.max(1), Ordering::SeqCst);
    }
    pub fn set_game_hwnd(&self, hwnd: isize) {
        self.game_hwnd.store(hwnd, Ordering::SeqCst);
    }

    /// 최근(PROG_TTL_MS 안) 프로그램적 이동 위치에 해당하면 true(= 사용자 드래그가 아님).
    pub fn is_programmatic(&self, x: i32, y: i32) -> bool {
        let mut g = self.prog.lock().unwrap();
        let now = Instant::now();
        g.retain(|(_, _, t)| now.duration_since(*t).as_millis() < PROG_TTL_MS);
        g.iter().any(|(px, py, _)| *px == x && *py == y)
    }

    fn record_prog(&self, x: i32, y: i32) {
        let mut g = self.prog.lock().unwrap();
        let now = Instant::now();
        g.retain(|(_, _, t)| now.duration_since(*t).as_millis() < PROG_TTL_MS);
        g.push((x, y, now));
        if g.len() > 64 {
            let drop = g.len() - 64;
            g.drain(0..drop);
        }
    }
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

/// 접힌 아이콘을 지정 위치로 즉시 옮긴다(SetWindowPos). 프로그램적 이동으로 기록한다.
pub fn move_to(target: Rect) {
    let f = follow();
    let our = f.our_hwnd.load(Ordering::SeqCst);
    if our == 0 {
        return;
    }
    f.record_prog(target.x, target.y);
    unsafe {
        SetWindowPos(
            our as HWND,
            std::ptr::null_mut(),
            target.x,
            target.y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
        );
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
    if let Some(client) = gametrack::client_rect_of(hwnd) {
        let size = f.size.load(Ordering::SeqCst).max(1);
        let (rx, ry) = (f.rel_x.load(Ordering::SeqCst), f.rel_y.load(Ordering::SeqCst));
        let t = geometry::tile_follow(client, size, size, rx, ry);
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
