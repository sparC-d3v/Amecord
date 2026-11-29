// the little flyout panel + the "loaded" banner. win32, dark, rounded corners
// via dwm. never steals focus (WS_EX_NOACTIVATE, no SetForegroundWindow).

use crate::detect::{locate, state_of, St};
use crate::win::*;
use std::cell::RefCell;
use std::fs;
use std::os::raw::c_void;
use std::path::PathBuf;

const WIDTH: i32 = 340;
const BANNER_W: i32 = 380;
const BANNER_H: i32 = 48;
const ITEM_H: i32 = 38;
const PAD: i32 = 14;

// colorref = 0x00bbggrr
const COL_BG: u32 = 0x0022_1f_1e; // #1e1f22
const COL_SEP: u32 = 0x0042_3e_3a; // #3a3e42
const COL_TXT: u32 = 0x00f5_f2_ef; // #eff2f5
const COL_SUB: u32 = 0x00a8_9c_94; // #949ca8
const COL_HOVER: u32 = 0x0038_32_2d; // #2d3238

#[derive(Clone, Copy, PartialEq)]
enum Action {
    OpenSettingsDir,
    OpenThemesDir,
}

struct Item {
    label: &'static str,
    action: Action,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Flyout,
    Banner,
}

struct Ui {
    mode: Mode,
    msg: String,
    status: String,
    items: Vec<Item>,
    rects: Vec<RECT>,
    hover: Option<usize>,
    font_title: isize,
    font_small: isize,
    font_item: isize,
    tracking: bool,
}

thread_local! {
    static UI: RefCell<Ui> = RefCell::new(Ui {
        mode: Mode::Flyout,
        msg: String::new(),
        status: String::new(),
        items: Vec::new(),
        rects: Vec::new(),
        hover: None,
        font_title: 0,
        font_small: 0,
        font_item: 0,
        tracking: false,
    });
}

fn data_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("DiscordPhoenix")
}

fn themes_dir() -> PathBuf {
    let dir = data_dir().join("themes");
    let _ = fs::create_dir_all(&dir);
    let readme = dir.join("README.txt");
    if !readme.exists() {
        let _ = fs::write(
            &readme,
            "ここにカスタムテーマファイルを置きます\r\nPhoenix(ネイティブ版)への自動適用は今後のAmecordで対応予定\r\n",
        );
    }
    let sample = dir.join("example.theme.css");
    if !sample.exists() {
        let _ = fs::write(
            &sample,
            "/* Amecord example theme\r\n   Phoenixへの自動適用は開発中。今はまだこのファイルは読まれません */\r\n",
        );
    }
    dir
}

fn read_gate_status() -> String {
    let exe = data_dir().join(r"app\Discord.exe");
    let Ok(data) = fs::read(&exe) else {
        return "Discord.exe が見つかりません".into();
    };
    match locate(&data) {
        Ok(site) => {
            let (cs, _) = state_of(&data, &site);
            match cs {
                St::Patched => "gate: OFF (Amecord patched)".into(),
                St::Original => "gate: ON (vanilla)".into(),
                St::Unknown => "gate: 状態不明".into(),
            }
        }
        Err(_) => "gate: 状態不明".into(),
    }
}

fn open_dir(dir: &PathBuf) {
    let p = wide(&dir.to_string_lossy());
    unsafe {
        ShellExecuteW(
            0,
            wide("open").as_ptr(),
            p.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn text(hdc: isize, s: &str, rc: RECT, color: u32, font: isize) {
    unsafe {
        SelectObject(hdc, font);
        SetTextColor(hdc, color);
        let w = wide(s);
        let mut r = rc;
        DrawTextW(hdc, w.as_ptr(), (w.len() - 1) as i32, &mut r, DT_SINGLELINE | DT_VCENTER);
    }
}

unsafe extern "system" fn wndproc(hwnd: isize, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_PAINT => UI.with_borrow_mut(|ui| {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let w = ps.rcPaint.right;
            let h = ps.rcPaint.bottom;
            SetBkMode(hdc, TRANSPARENT);

            let bg = CreateSolidBrush(COL_BG);
            FillRect(hdc, &ps.rcPaint, bg);
            DeleteObject(bg as *mut _);

            if ui.mode == Mode::Banner {
                // one centered line
                text(
                    hdc,
                    &ui.msg,
                    RECT { left: 10, top: 0, right: w - 10, bottom: h },
                    COL_TXT,
                    ui.font_item,
                );
                EndPaint(hwnd, &ps);
                return 0;
            }

            text(hdc, "Amecord", RECT { left: PAD, top: 12, right: w - PAD, bottom: 36 }, COL_TXT, ui.font_title);
            text(hdc, &ui.status, RECT { left: PAD, top: 36, right: w - PAD, bottom: 54 }, COL_SUB, ui.font_small);

            let msg_y = if ui.msg.is_empty() { 54 } else { 72 };
            if !ui.msg.is_empty() {
                text(hdc, &ui.msg, RECT { left: PAD, top: 54, right: w - PAD, bottom: 70 }, COL_SUB, ui.font_small);
            }

            let sep = CreateSolidBrush(COL_SEP);
            FillRect(hdc, &RECT { left: 0, top: msg_y + 8, right: w, bottom: msg_y + 9 }, sep);
            DeleteObject(sep as *mut _);

            ui.rects.clear();
            let mut y = msg_y + 14;
            for (i, item) in ui.items.iter().enumerate() {
                let rc = RECT { left: 6, top: y, right: w - 6, bottom: y + ITEM_H };
                if ui.hover == Some(i) {
                    let hb = CreateSolidBrush(COL_HOVER);
                    FillRect(hdc, &rc, hb);
                    DeleteObject(hb as *mut _);
                }
                text(
                    hdc,
                    item.label,
                    RECT { left: PAD + 6, top: y, right: w - PAD - 6, bottom: y + ITEM_H },
                    if ui.hover == Some(i) { COL_TXT } else { COL_SUB },
                    ui.font_item,
                );
                ui.rects.push(rc);
                y += ITEM_H;
            }
            EndPaint(hwnd, &ps);
            0
        }),
        WM_MOUSEMOVE => UI.with_borrow_mut(|ui| {
            if ui.mode == Mode::Banner {
                return 0;
            }
            let mx = (l & 0xFFFF) as u16 as i32;
            let my = ((l >> 16) & 0xFFFF) as u16 as i32;
            let idx = ui
                .rects
                .iter()
                .position(|r| mx >= r.left && mx < r.right && my >= r.top && my < r.bottom);
            if idx != ui.hover {
                ui.hover = idx;
                unsafe {
                    UpdateWindow(hwnd);
                }
            }
            if !ui.tracking {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                if unsafe { TrackMouseEvent(&mut tme) } != 0 {
                    ui.tracking = true;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, w, l) }
        }),
        WM_MOUSELEAVE => UI.with_borrow_mut(|ui| {
            ui.tracking = false;
            if ui.hover.is_some() {
                ui.hover = None;
                unsafe {
                    UpdateWindow(hwnd);
                }
            }
            0
        }),
        WM_LBUTTONDOWN => UI.with_borrow(|ui| {
            if ui.mode == Mode::Banner {
                unsafe {
                    DestroyWindow(hwnd);
                }
                return 0;
            }
            let mx = (l & 0xFFFF) as u16 as i32;
            let my = ((l >> 16) & 0xFFFF) as u16 as i32;
            if let Some(i) = ui
                .rects
                .iter()
                .position(|r| mx >= r.left && mx < r.right && my >= r.top && my < r.bottom)
            {
                match ui.items[i].action {
                    Action::OpenSettingsDir => open_dir(&data_dir()),
                    Action::OpenThemesDir => open_dir(&themes_dir()),
                }
                unsafe {
                    DestroyWindow(hwnd);
                }
            }
            0
        }),
        WM_KEYDOWN => {
            if w == 0x1B {
                unsafe {
                    DestroyWindow(hwnd);
                }
            }
            0
        }
        WM_TIMER => {
            unsafe {
                DestroyWindow(hwnd);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

fn make_font(h: i32, weight: i32) -> isize {
    unsafe { CreateFontW(h, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr()) }
}

fn run_window(width: i32, height: i32, x: i32, y: i32, timer_ms: u32) -> Result<(), String> {
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide("amecord_widget");
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: inst,
            hIcon: 0,
            hCursor: LoadCursorW(0, IDC_ARROW),
            hbrBackground: 0,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            wide("amecord").as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x, y, width, height,
            0, 0, inst, std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err("CreateWindowExW failed".into());
        }
        let pref: u32 = DWMWCP_ROUND;
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const u32 as *const c_void, 4);
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        UpdateWindow(hwnd);
        // no SetForegroundWindow / SetFocus on purpose: our windows must never
        // steal focus (fullscreen games etc). clicks still work unactivated.
        SetTimer(hwnd, 1, timer_ms, 0);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

/// the bottom-right flyout with the folder shortcuts
pub fn show(msg: &str) -> Result<(), String> {
    let status = read_gate_status();

    UI.with_borrow_mut(|ui| {
        ui.mode = Mode::Flyout;
        ui.msg = msg.to_string();
        ui.status = status;
        ui.items = vec![
            Item { label: "設定フォルダを開く", action: Action::OpenSettingsDir },
            Item { label: "テーマフォルダを開く", action: Action::OpenThemesDir },
        ];
        ui.font_title = make_font(-17, 600);
        ui.font_small = make_font(-12, 400);
        ui.font_item = make_font(-13, 400);
    });

    let items_n = UI.with_borrow(|ui| ui.items.len() as i32);
    let msg_h = if msg.is_empty() { 0 } else { 16 };
    let height = 78 + msg_h + 6 + items_n * ITEM_H + 10;

    let mut wa = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut c_void, 0);
    }
    let x = wa.right - WIDTH - 12;
    let y = wa.bottom - height - 12;
    run_window(WIDTH, height, x, y, 15_000)
}

/// slim "Amecord Loaded ^^" banner at the top of the screen
pub fn banner(msg: &str) -> Result<(), String> {
    UI.with_borrow_mut(|ui| {
        ui.mode = Mode::Banner;
        ui.msg = msg.to_string();
        ui.items = Vec::new();
        ui.font_item = make_font(-14, 600);
    });

    let mut wa = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut c_void, 0);
    }
    let x = wa.left + (wa.right - wa.left - BANNER_W) / 2;
    let y = wa.top + 8;
    run_window(BANNER_W, BANNER_H, x, y, 4_000)
}
