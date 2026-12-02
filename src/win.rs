// raw win32 ffi, no crates. only what the widget needs.

#![allow(non_snake_case)]

use std::os::raw::{c_int, c_void};

pub type HWND = isize;
pub type HDC = isize;
pub type HBRUSH = isize;
pub type HFONT = isize;
pub type HCURSOR = isize;
pub type HINSTANCE = isize;
pub type HRESULT = i32;
pub type BOOL = i32;
pub type LRESULT = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type WNDPROC = Option<unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT>;

pub type UINT = u32;
pub type DWORD = u32;

pub const WM_DESTROY: UINT = 2;
pub const WM_PAINT: UINT = 0x0F;
pub const WM_ERASEBKGND: UINT = 0x14;
pub const WM_KEYDOWN: UINT = 0x100;
pub const WM_TIMER: UINT = 0x113;
pub const WM_MOUSEMOVE: UINT = 0x200;
pub const WM_LBUTTONDOWN: UINT = 0x201;
pub const WM_MOUSELEAVE: UINT = 0x2A3;

pub const WS_POPUP: DWORD = 0x8000_0000;
pub const WS_VISIBLE: DWORD = 0x1000_0000;
pub const WS_EX_TOPMOST: DWORD = 0x8;
pub const WS_EX_TOOLWINDOW: DWORD = 0x80;
pub const WS_EX_NOACTIVATE: DWORD = 0x0800_0000;

pub const SW_SHOWNOACTIVATE: c_int = 4;
pub const SW_SHOWNORMAL: c_int = 1;

pub const TRANSPARENT: c_int = 1;
pub const DT_SINGLELINE: UINT = 0x20;
pub const DT_VCENTER: UINT = 0x4;
pub const DT_CALCRECT: UINT = 0x400;
pub const DT_WORDBREAK: UINT = 0x10;

pub const SPI_GETWORKAREA: UINT = 0x0048;
pub const IDC_ARROW: u16 = 32512;

pub const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
pub const DWMWCP_ROUND: u32 = 2;

pub const WS_CHILD: DWORD = 0x4000_0000;

pub const HWND_TOP: isize = 0;
pub const SWP_NOMOVE: UINT = 0x2;
pub const SWP_NOSIZE: UINT = 0x1;

pub const TH32CS_SNAPPROCESS: DWORD = 0x2;
pub const INVALID_HANDLE_VALUE: isize = -1;

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct RECT {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct POINT {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
pub struct MSG {
    pub hwnd: HWND,
    pub message: UINT,
    pub wParam: WPARAM,
    pub lParam: LPARAM,
    pub time: DWORD,
    pub pt: POINT,
}

#[repr(C)]
pub struct WNDCLASSW {
    pub style: UINT,
    pub lpfnWndProc: WNDPROC,
    pub cbClsExtra: c_int,
    pub cbWndExtra: c_int,
    pub hInstance: HINSTANCE,
    pub hIcon: isize,
    pub hCursor: HCURSOR,
    pub hbrBackground: HBRUSH,
    pub lpszMenuName: *const u16,
    pub lpszClassName: *const u16,
}

#[repr(C)]
pub struct PAINTSTRUCT {
    pub hdc: HDC,
    pub fErase: BOOL,
    pub rcPaint: RECT,
    pub fRestore: BOOL,
    pub fIncUpdate: BOOL,
    pub rgbReserved: [u8; 32],
}

#[repr(C)]
pub struct TRACKMOUSEEVENT {
    pub cbSize: DWORD,
    pub dwFlags: DWORD,
    pub hwndTrack: HWND,
    pub dwHoverTime: DWORD,
}

pub const TME_LEAVE: DWORD = 2;

#[repr(C)]
pub struct PROCESSENTRY32W {
    pub dwSize: DWORD,
    pub cntUsage: DWORD,
    pub th32ProcessID: DWORD,
    pub th32DefaultHeapID: usize,
    pub th32ModuleID: DWORD,
    pub cntThreads: DWORD,
    pub th32ParentProcessID: DWORD,
    pub pcPriClassBase: isize,
    pub dwFlags: DWORD,
    pub szExeFile: [u16; 260],
}

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(lp: *const WNDCLASSW) -> u16;
    pub fn CreateWindowExW(
        ex: DWORD, class: *const u16, name: *const u16, style: DWORD,
        x: c_int, y: c_int, w: c_int, h: c_int,
        parent: HWND, menu: isize, inst: isize, param: *mut c_void,
    ) -> HWND;
    pub fn DefWindowProcW(hwnd: HWND, msg: UINT, w: WPARAM, l: LPARAM) -> LRESULT;
    pub fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: UINT, max: UINT) -> BOOL;
    pub fn TranslateMessage(msg: *const MSG) -> BOOL;
    pub fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    pub fn PostQuitMessage(n: c_int);
    pub fn ShowWindow(hwnd: HWND, cmd: c_int) -> BOOL;
    pub fn UpdateWindow(hwnd: HWND) -> BOOL;
    pub fn DestroyWindow(hwnd: HWND) -> BOOL;
    pub fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> BOOL;
    pub fn FillRect(hdc: HDC, rc: *const RECT, brush: HBRUSH) -> c_int;
    pub fn CreateSolidBrush(color: u32) -> HBRUSH;
    pub fn DeleteObject(obj: *mut c_void) -> BOOL;
    pub fn SetBkMode(hdc: HDC, mode: c_int) -> c_int;
    pub fn SetTextColor(hdc: HDC, color: u32) -> u32;
    pub fn DrawTextW(hdc: HDC, text: *const u16, len: c_int, rc: *mut RECT, fmt: UINT) -> c_int;
    pub fn LoadCursorW(inst: isize, id: u16) -> HCURSOR;
    pub fn SystemParametersInfoW(action: UINT, ui: UINT, pv: *mut c_void, ini: UINT) -> BOOL;
    pub fn TrackMouseEvent(tme: *mut TRACKMOUSEEVENT) -> BOOL;
    pub fn SetTimer(hwnd: HWND, id: usize, ms: u32, f: usize) -> usize;
    pub fn GetModuleHandleW(name: *const u16) -> isize;
    pub fn EnumWindows(cb: WNDENUMPROC, lparam: LPARAM) -> BOOL;
    pub fn GetWindowThreadProcessId(hwnd: HWND, pid: *mut DWORD) -> DWORD;
    pub fn IsWindowVisible(hwnd: HWND) -> BOOL;
    pub fn GetClientRect(hwnd: HWND, rc: *mut RECT) -> BOOL;
    pub fn SetParent(child: HWND, parent: HWND) -> HWND;
    pub fn SetWindowPos(hwnd: HWND, after: HWND, x: c_int, y: c_int, w: c_int, h: c_int, flags: UINT) -> BOOL;
    pub fn SetWindowRgn(hwnd: HWND, rgn: isize, redraw: BOOL) -> BOOL;
    pub fn SetFocus(hwnd: HWND) -> HWND;
    pub fn SendMessageTimeoutW(
        hwnd: HWND, msg: UINT, w: usize, l: isize, flags: UINT, timeout: UINT, result: *mut usize,
    ) -> usize;
}

pub type WNDENUMPROC = Option<unsafe extern "system" fn(HWND, LPARAM) -> BOOL>;

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateRoundRectRgn(x1: c_int, y1: c_int, x2: c_int, y2: c_int, w: c_int, h: c_int) -> isize;
    pub fn RemoveFontResourceW(path: *const u16) -> BOOL;
    pub fn AddFontResourceW(path: *const u16) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateToolhelp32Snapshot(flags: DWORD, pid: DWORD) -> isize;
    pub fn Process32FirstW(snap: isize, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn Process32NextW(snap: isize, entry: *mut PROCESSENTRY32W) -> BOOL;
    pub fn CloseHandle(h: isize) -> BOOL;
    pub fn OpenProcess(access: DWORD, inherit: BOOL, pid: DWORD) -> isize;
    pub fn VirtualAllocEx(proc_: isize, addr: isize, size: usize, typ: DWORD, protect: DWORD) -> isize;
    pub fn VirtualFreeEx(proc_: isize, addr: isize, size: usize, typ: DWORD) -> BOOL;
    pub fn WriteProcessMemory(proc_: isize, addr: isize, buf: *const c_void, size: usize, written: *mut usize) -> BOOL;
    pub fn CreateRemoteThread(proc_: isize, attr: *mut c_void, stack: usize, start: isize, param: *mut c_void, flags: DWORD, tid: *mut DWORD) -> isize;
    pub fn ResumeThread(thread: isize) -> DWORD;
    pub fn WaitForSingleObject(h: isize, ms: DWORD) -> DWORD;
    pub fn GetExitCodeThread(h: isize, code: *mut DWORD) -> BOOL;
    pub fn GetProcAddress(mod_: isize, name: *const u8) -> isize;
    pub fn GetLastError() -> DWORD;
    pub fn SetLastError(code: DWORD);
    pub fn CreateProcessW(
        app: *const u16, cmd: *mut u16, pa: *mut c_void, ta: *mut c_void, inherit: BOOL,
        flags: DWORD, env: *mut c_void, dir: *const u16, si: *mut STARTUPINFOW, pi: *mut PROCESS_INFORMATION,
    ) -> BOOL;
}

#[repr(C)]
pub struct STARTUPINFOW {
    pub cb: DWORD,
    pub reserved: *mut u16,
    pub desktop: *mut u16,
    pub title: *mut u16,
    pub x: DWORD,
    pub y: DWORD,
    pub w: DWORD,
    pub h: DWORD,
    pub countx: DWORD,
    pub county: DWORD,
    pub fill: DWORD,
    pub flags: DWORD,
    pub showcmd: u16,
    pub cbres2: u16,
    pub cbres: u16,
    pub stdin: isize,
    pub stdout: isize,
    pub stderr: isize,
}

#[repr(C)]
pub struct PROCESS_INFORMATION {
    pub process: isize,
    pub thread: isize,
    pub pid: DWORD,
    pub tid: DWORD,
}

pub const PROCESS_ALL_ACCESS: DWORD = 0x001F_0FFF;
pub const MEM_COMMIT: DWORD = 0x1000;
pub const MEM_RESERVE: DWORD = 0x2000;
pub const MEM_RELEASE: DWORD = 0x8000;
pub const PAGE_READWRITE: DWORD = 0x04;
pub const CREATE_SUSPENDED: DWORD = 0x4;
pub const INFINITE: DWORD = 0xFFFF_FFFF;

#[link(name = "gdi32")]
extern "system" {
    pub fn SelectObject(hdc: HDC, obj: isize) -> isize;
    pub fn CreateFontW(
        h: c_int, w: c_int, esc: c_int, orient: c_int, weight: c_int,
        italic: DWORD, under: DWORD, strike: DWORD, charset: DWORD,
        outprec: DWORD, clipprec: DWORD, quality: DWORD, pitchfam: DWORD, face: *const u16,
    ) -> HFONT;
}

#[link(name = "dwmapi")]
extern "system" {
    pub fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, value: *const c_void, size: u32) -> HRESULT;
}

#[link(name = "shell32")]
extern "system" {
    pub fn ShellExecuteW(
        hwnd: HWND, verb: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: c_int,
    ) -> usize;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
