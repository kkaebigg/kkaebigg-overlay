// 게임 창을 읽기 전용으로만 조회한다: 프로세스 이름·창 위치·최소화 상태.
// 메모리 접근, 주입, 훅, 입력 전송, 창 이동/크기 변경은 하지 않는다.
#![cfg(windows)]

use crate::geometry::Rect;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, MAX_PATH, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetClientRect, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE,
    GW_OWNER, WS_EX_TOOLWINDOW,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    NotFound,
    Minimized,
    Visible { rect: Rect, pid: u32 },
}

/// 지금 포그라운드 창 정보(읽기 전용). `rect` 가 None 이면 겹침 판정에서 제외한다
/// (최소화·보이지 않음·작업표시줄/바탕화면 등).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Foreground {
    pub pid: Option<u32>,
    pub rect: Option<Rect>,
}

struct Scan {
    target: String,
    best: HWND,
    best_area: i64,
}

unsafe fn process_name(pid: u32) -> Option<String> {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return None;
    }
    let mut buf = [0u16; MAX_PATH as usize];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
    CloseHandle(h);
    if ok == 0 || len == 0 {
        return None;
    }
    let full = OsString::from_wide(&buf[..len as usize])
        .to_string_lossy()
        .into_owned();
    let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
    Some(base.to_lowercase())
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> i32 {
    let scan = &mut *(lparam as *mut Scan);
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    if !GetWindow(hwnd, GW_OWNER).is_null() {
        return 1;
    }
    if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & (WS_EX_TOOLWINDOW as isize) != 0 {
        return 1;
    }
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid == 0 {
        return 1;
    }
    if process_name(pid).as_deref() == Some(scan.target.as_str()) {
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(hwnd, &mut r) != 0 {
            let area = (r.right - r.left).max(0) as i64 * (r.bottom - r.top).max(0) as i64;
            if area > scan.best_area {
                scan.best_area = area;
                scan.best = hwnd;
            }
        }
    }
    1
}

unsafe fn resolve(target: &str, cached: &mut isize) -> HWND {
    if *cached != 0 {
        let h = *cached as HWND;
        if IsWindow(h) != 0 && IsWindowVisible(h) != 0 {
            return h;
        }
        *cached = 0;
    }
    let mut scan = Scan {
        target: target.to_lowercase(),
        best: std::ptr::null_mut(),
        best_area: 0,
    };
    EnumWindows(Some(enum_cb), &mut scan as *mut Scan as LPARAM);
    *cached = scan.best as isize;
    scan.best
}

/// 주어진 HWND 의 클라이언트 영역(화면 좌표)을 돌려준다. 따라가기 훅이 쓰는 공개 창구.
/// 위치만 읽고 창을 건드리지 않는다.
///
/// # Safety
/// `hwnd` 는 유효한 창 핸들이어야 한다.
pub unsafe fn client_rect_of(hwnd: HWND) -> Option<Rect> {
    client_rect_screen(hwnd)
}

/// 창의 클라이언트 영역(제목줄·테두리 제외)을 화면 좌표 Rect 로 돌려준다.
unsafe fn client_rect_screen(hwnd: HWND) -> Option<Rect> {
    let mut c: RECT = std::mem::zeroed();
    if GetClientRect(hwnd, &mut c) == 0 {
        return None;
    }
    let mut origin = POINT { x: 0, y: 0 };
    if ClientToScreen(hwnd, &mut origin) == 0 {
        return None;
    }
    Some(Rect::new(
        origin.x,
        origin.y,
        (c.right - c.left).max(0),
        (c.bottom - c.top).max(0),
    ))
}

/// 대상 프로세스의 보이는 최상위 창(가장 큰 것)을 찾아 상태를 돌려준다.
/// 기준 영역은 창 전체가 아니라 클라이언트 영역(제목줄·테두리 제외)이다.
/// `cached` 는 호출자가 보관하는 HWND(0=없음); 유효하면 재사용해 EnumWindows 를 아낀다.
pub fn query(target: &str, cached: &mut isize) -> GameState {
    unsafe {
        let hwnd = resolve(target, cached);
        if hwnd.is_null() {
            return GameState::NotFound;
        }
        if IsIconic(hwnd) != 0 {
            return GameState::Minimized;
        }
        let Some(rect) = client_rect_screen(hwnd) else {
            return GameState::NotFound;
        };
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        GameState::Visible { rect, pid }
    }
}

/// 작업표시줄·바탕화면 등 겹침 판정에서 빼야 할 셸 창인지 클래스 이름으로 본다.
unsafe fn is_shell_class(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
    if n <= 0 {
        return false;
    }
    let name = OsString::from_wide(&buf[..n as usize])
        .to_string_lossy()
        .into_owned();
    matches!(
        name.as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "Progman"
            | "WorkerW"
            | "NotifyIconOverflowWindow"
    )
}

/// 지금 포그라운드 창 정보(소유 pid·화면 Rect). 위치·클래스 이름만 읽는다(이동·주입 없음).
/// 최소화·보이지 않음·셸 창(작업표시줄/바탕화면)은 rect=None 으로 돌려 겹침 판정에서 뺀다.
pub fn foreground_info() -> Foreground {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return Foreground::default();
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        let pid = if pid == 0 { None } else { Some(pid) };
        let rect = if IsIconic(hwnd) != 0 || IsWindowVisible(hwnd) == 0 || is_shell_class(hwnd) {
            None
        } else {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(hwnd, &mut r) != 0 {
                Some(Rect::new(
                    r.left,
                    r.top,
                    (r.right - r.left).max(0),
                    (r.bottom - r.top).max(0),
                ))
            } else {
                None
            }
        };
        Foreground { pid, rect }
    }
}
