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
    OpenLogPanel,
    OpenAmecordSettings,
}

struct Item {
    label: &'static str,
    action: Action,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Flyout,
    Banner,
    LogPanel,
    SettingsPanel,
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
    scroll: i32,   // px scrolled up from the bottom (log panel)
    wheel_acc: i32,
    confirm: Option<usize>, // settings row armed for a second click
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
        scroll: 0,
        wheel_acc: 0,
        confirm: None,
    });
}

// (label, cfg key, safe to toggle while discord runs)
const FEATURES: [(&str, &str, bool); 5] = [
    ("ゲートバイパス", "gate", false),
    ("開発者モード解放", "dev", false),
    ("キルスイッチ無効化", "killswitch", false),
    ("Premium機能解放", "premium", true),
    ("メッセージロガー", "messagelogger", true),
];

fn settings_cfg() -> crate::cfg::Cfg {
    crate::cfg::read(&data_dir())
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

fn spawn_panel() {
    let _ = std::env::current_exe().and_then(|me| {
        std::process::Command::new(me).arg("panel").spawn()
    });
}

fn spawn_settings() {
    let _ = std::env::current_exe().and_then(|me| {
        let mut c = std::process::Command::new(me);
        c.arg("settings");
        c.spawn()
    });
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

            if ui.mode == Mode::LogPanel {
                // header
                text(hdc, "Amecord Log", RECT { left: PAD, top: 8, right: w - 40, bottom: 30 }, COL_TXT, ui.font_title);
                text(hdc, "×", RECT { left: w - 34, top: 4, right: w - 8, bottom: 30 }, COL_SUB, ui.font_title);

                let sep = CreateSolidBrush(COL_SEP);
                FillRect(hdc, &RECT { left: 0, top: 34, right: w, bottom: 35 }, sep);
                DeleteObject(sep as *mut _);

                let events = crate::logger::read_events();
                let mut y = h + ui.scroll; // start below the bottom edge (scroll moves up)
                for ev in events.iter().rev() {
                    let (color, label) = match ev.kind.as_str() {
                        "deleted" => (0x0042_3f_f2, "deleted"),
                        "edited" => (0x003d_c0_fa, "edited"),
                        _ => (COL_SUB, "sent"),
                    };
                    let line = if label == "sent" {
                        format!("{}  {}", ev.author, ev.content)
                    } else {
                        format!("[{}] {}  {}", label, ev.author, ev.content)
                    };
                    let wtext = wide(&line);
                    let mut mrc = RECT { left: 10, top: 0, right: w - 20, bottom: 0 };
                    unsafe {
                        SelectObject(hdc, ui.font_item);
                        DrawTextW(hdc, wtext.as_ptr(), -1, &mut mrc, DT_CALCRECT | DT_WORDBREAK);
                    }
                    let eh = (mrc.bottom - mrc.top).max(18) + 8;
                    let top = y - eh;
                    if top > 35 && y <= h {
                        let mut drc = RECT { left: 10, top, right: w - 10, bottom: y };
                        unsafe {
                            SelectObject(hdc, ui.font_item);
                            SetTextColor(hdc, color);
                            DrawTextW(hdc, wtext.as_ptr(), -1, &mut drc, DT_WORDBREAK);
                        }
                    }
                    y -= eh + 4;
                    if y < 35 {
                        break;
                    }
                }
                EndPaint(hwnd, &ps);
                return 0;
            }

            if ui.mode == Mode::SettingsPanel {
                text(hdc, "Amecord", RECT { left: PAD, top: 10, right: w - 40, bottom: 32 }, COL_TXT, ui.font_title);
                text(hdc, "×", RECT { left: w - 34, top: 6, right: w - 8, bottom: 32 }, COL_SUB, ui.font_title);

                let sep = CreateSolidBrush(COL_SEP);
                FillRect(hdc, &RECT { left: 0, top: 38, right: w, bottom: 39 }, sep);
                DeleteObject(sep as *mut _);

                let cfg = settings_cfg();
                ui.rects.clear();
                let mut y = 50;
                for (i, (label, key, _live)) in FEATURES.iter().enumerate() {
                    let rc = RECT { left: 4, top: y, right: w - 4, bottom: y + 44 };
                    if ui.hover == Some(i) {
                        let hb = CreateSolidBrush(COL_HOVER);
                        FillRect(hdc, &rc, hb);
                        DeleteObject(hb as *mut _);
                    }
                    text(
                        hdc,
                        label,
                        RECT { left: PAD + 4, top: y, right: w - 90, bottom: y + 44 },
                        if ui.hover == Some(i) { COL_TXT } else { COL_SUB },
                        ui.font_item,
                    );
                    let on = match *key {
                        "gate" => cfg.gate,
                        "dev" => cfg.dev,
                        "killswitch" => cfg.killswitch,
                        "premium" => cfg.premium,
                        _ => cfg.messagelogger,
                    };
                    let (pill_bg, pill_tx) = if on {
                        (0x0024_7d_3a, COL_TXT) // green-ish
                    } else {
                        (0x003a_3e_42, COL_SUB)
                    };
                    let pill = RECT { left: w - 78, top: y + 12, right: w - 16, bottom: y + 32 };
                    let pb = CreateSolidBrush(pill_bg);
                    FillRect(hdc, &pill, pb);
                    DeleteObject(pb as *mut _);
                    text(hdc, if on { "ON" } else { "OFF" }, pill, pill_tx, ui.font_small);
                    ui.rects.push(rc);
                    y += 44;
                }

                let sep = CreateSolidBrush(COL_SEP);
                FillRect(hdc, &RECT { left: 0, top: y + 4, right: w, bottom: y + 5 }, sep);
                DeleteObject(sep as *mut _);

                let note = if ui.confirm.is_some() {
                    "もう一度クリックで適用 (Discordが再起動されます)".to_string()
                } else if ui.status.is_empty() {
                    "パッチ系の切替時はDiscordが再起動されます".to_string()
                } else {
                    ui.status.clone()
                };
                text(hdc, &note, RECT { left: PAD, top: y + 10, right: w - PAD, bottom: y + 40 }, COL_SUB, ui.font_small);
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
        WM_LBUTTONDOWN => {
            if UI.with_borrow(|ui| ui.mode == Mode::SettingsPanel) {
                return settings_click(hwnd, l);
            }
            UI.with_borrow(|ui| {
            if ui.mode == Mode::Banner {
                unsafe {
                    DestroyWindow(hwnd);
                }
                return 0;
            }
            if ui.mode == Mode::LogPanel {
                let mx = (l & 0xFFFF) as u16 as i32;
                let my = ((l >> 16) & 0xFFFF) as u16 as i32;
                let mut rc = RECT::default();
                unsafe {
                    GetClientRect(hwnd, &mut rc);
                }
                // close X hit zone (mirrors the paint coords)
                if mx >= rc.right - 34 && mx <= rc.right - 8 && my >= 4 && my <= 30 {
                    unsafe {
                        DestroyWindow(hwnd);
                    }
                    return 0;
                }
                unsafe {
                    SetFocus(hwnd);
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
                    Action::OpenLogPanel => spawn_panel(),
                    Action::OpenAmecordSettings => spawn_settings(),
                }
                unsafe {
                    DestroyWindow(hwnd);
                }
            }
            0
            })
        }
        WM_MOUSEWHEEL => UI.with_borrow_mut(|ui| {
            if ui.mode != Mode::LogPanel {
                return 0;
            }
            let delta = ((w >> 16) as i16) as i32;
            ui.wheel_acc += delta;
            while ui.wheel_acc >= 120 {
                ui.wheel_acc -= 120;
                ui.scroll += 44;
            }
            while ui.wheel_acc <= -120 {
                ui.wheel_acc += 120;
                ui.scroll -= 44;
            }
            unsafe {
                UpdateWindow(hwnd);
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
        WM_TIMER => UI.with_borrow_mut(|ui| {
            if ui.mode == Mode::LogPanel || ui.mode == Mode::SettingsPanel {
                // refresh view; keep the window alive while discord lives
                unsafe {
                    UpdateWindow(hwnd);
                }
                return 0;
            }
            unsafe {
                DestroyWindow(hwnd);
            }
            0
        }),
        WM_ERASEBKGND => 1,
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, w, l) },
    }
}

// click handling for the settings window (owns its borrow because it mutates)
fn settings_click(hwnd: isize, l: isize) -> isize {
    let mx = (l & 0xFFFF) as u16 as i32;
    let my = ((l >> 16) & 0xFFFF) as u16 as i32;
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(hwnd, &mut rc);
    }
    if mx >= rc.right - 34 && mx <= rc.right - 8 && my >= 6 && my <= 32 {
        unsafe {
            DestroyWindow(hwnd);
        }
        return 0;
    }
    UI.with_borrow_mut(|ui| {
        let Some(i) = ui
            .rects
            .iter()
            .position(|r| mx >= r.left && mx < r.right && my >= r.top && my < r.bottom)
        else {
            return;
        };
        let (label, key, live) = FEATURES[i];
        let cfg = settings_cfg();
        let on = match key {
            "gate" => cfg.gate,
            "dev" => cfg.dev,
            "killswitch" => cfg.killswitch,
            "premium" => cfg.premium,
            _ => cfg.messagelogger,
        };
        // byte patches rewrite discord.exe: ask twice while it runs
        if ui.confirm != Some(i) && !live && crate::discord::running() {
            ui.confirm = Some(i);
            ui.status.clear();
            unsafe {
                UpdateWindow(hwnd);
            }
            return;
        }
        ui.confirm = None;
        let exe = data_dir().join(r"app\Discord.exe");
        let opts = crate::actions::Opts { no_kill: false, no_launch: false, no_watch: false };
        let res = crate::actions::toggle(&exe, &opts, key, !on);
        ui.status = match res {
            Ok(()) => format!("{} = {} ({})", label, if on { "off" } else { "on" }, key),
            Err(e) => format!("[!] {}", e),
        };
        unsafe {
            UpdateWindow(hwnd);
        }
    });
    0
}

// staged window creation test: prints which step fails in odd contexts
pub fn win_test() -> Result<(), String> {
    let mut log = String::new();
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());

        let mut wa = RECT::default();
        let spi = SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut c_void, 0);
        log.push_str(&format!("SPI ok={} err={} wa=({},{},{},{})\n",
            spi, GetLastError(), wa.left, wa.top, wa.right, wa.bottom));

        let class = wide("amecord_wintest");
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
        let atm = RegisterClassW(&wc);
        log.push_str(&format!("RegisterClass atom={} err={}\n", atm, GetLastError()));

        let styles: [(&str, u32); 3] = [
            ("popup+ex", WS_POPUP | WS_VISIBLE),
            ("popup only", WS_POPUP),
            ("overlapped", 0x00C0_0000 | WS_VISIBLE),
        ];
        for (name, style) in styles {
            SetLastError(0xDEAD_BEEF);
            let hwnd = CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                wide("t").as_ptr(),
                style,
                100, 100, 300, 200,
                0, 0, inst, std::ptr::null_mut(),
            );
            log.push_str(&format!("create {} hwnd={} err={:X}\n", name, hwnd, GetLastError()));
            if hwnd != 0 {
                DestroyWindow(hwnd);
            }
        }
    }
    let _ = std::fs::write(std::env::temp_dir().join("amecord_wintest.txt"), &log);
    print!("{}", log);
    Ok(())
}

fn make_font(h: i32, weight: i32) -> isize {
    unsafe { CreateFontW(h, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr()) }
}

fn run_window(width: i32, height: i32, x: i32, y: i32, timer_ms: u32) -> Result<(), String> {
    if std::env::var("AMECORD_WINDBG").map(|v| v == "1").unwrap_or(false) {
        eprintln!("[win] {}x{} at {},{}", width, height, x, y);
    }
    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide("amecord_flyout");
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
            let err = unsafe { GetLastError() };
            return Err(format!("CreateWindowExW failed (GetLastError={})", err));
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
            Item { label: "Amecord設定", action: Action::OpenAmecordSettings },
            Item { label: "設定フォルダを開く", action: Action::OpenSettingsDir },
            Item { label: "テーマフォルダを開く", action: Action::OpenThemesDir },
            Item { label: "メッセージログを開く", action: Action::OpenLogPanel },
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

/// the in-discord message log panel (deleted=red, edited=yellow)
pub fn log_panel() -> Result<(), String> {
    UI.with_borrow_mut(|ui| {
        ui.mode = Mode::LogPanel;
        ui.msg = String::new();
        ui.items = Vec::new();
        ui.font_title = make_font(-15, 600);
        ui.font_item = make_font(-13, 400);
        ui.scroll = 0;
    });

    let Some(parent) = wait_discord_window(10_000) else {
        return Err("discord window not found".into());
    };
    let mut rc = RECT::default();
    unsafe {
        GetClientRect(parent, &mut rc);
    }
    let w = 480;
    let h = (rc.bottom - rc.top).saturating_sub(50).max(300) as i32;
    let x = (rc.right - rc.left) - w - 16;
    let y = 30;

    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide("amecord_logpanel");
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
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE,
            x, y, w, h,
            parent, 0, inst, std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err("CreateWindowExW (panel) failed".into());
        }
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, 12, 12);
        SetWindowRgn(hwnd, rgn, 1);
        SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        UpdateWindow(hwnd);
        SetFocus(hwnd);
        SetTimer(hwnd, 1, 2_000, 0);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}

/// the amecord settings window (top level, survives discord restarts)
pub fn settings_panel() -> Result<(), String> {
    UI.with_borrow_mut(|ui| {
        ui.mode = Mode::SettingsPanel;
        ui.msg = String::new();
        ui.status = String::new();
        ui.confirm = None;
        ui.items = Vec::new();
        ui.font_title = make_font(-15, 600);
        ui.font_small = make_font(-12, 400);
        ui.font_item = make_font(-13, 400);
    });

    let height = 50 + FEATURES.len() as i32 * 44 + 50;
    let mut wa = RECT::default();
    unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut wa as *mut _ as *mut c_void, 0);
    }
    let x = wa.right - WIDTH - 12;
    let y = wa.top + 60;
    run_window(WIDTH, height, x, y, 3_000)
}

/// slim "Amecord Loaded ^^" banner at the top of the screen
pub fn banner(msg: &str) -> Result<(), String> {    UI.with_borrow_mut(|ui| {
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

thread_local! {
    static ENUMED: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// largest visible top-level window belonging to `pid`
fn main_window_of_pid(pid: u32) -> Option<isize> {
    unsafe extern "system" fn cb(hwnd: isize, _l: isize) -> i32 {
        let mut pid: u32 = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut pid);
            let want = ENUMED.with_borrow(|v| v.first().copied().unwrap_or(0));
            if pid as isize == want && IsWindowVisible(hwnd) != 0 {
                ENUMED.with_borrow_mut(|v| v.push(hwnd));
            }
        }
        1
    }
    // stash the pid in slot 0
    ENUMED.with_borrow_mut(|v| {
        v.clear();
        v.push(pid as isize);
    });
    unsafe {
        EnumWindows(Some(cb), 0);
    }
    let mut best: Option<(isize, i64)> = None;
    ENUMED.with_borrow(|v| {
        for &h in v.iter().skip(1) {
            let mut rc = RECT::default();
            unsafe { GetClientRect(h, &mut rc) };
            let area = (rc.right - rc.left) as i64 * (rc.bottom - rc.top) as i64;
            if area > 100_000 && best.map(|(_, a)| area > a).unwrap_or(true) {
                best = Some((h, area));
            }
        }
    });
    best.map(|(h, _)| h)
}

/// wait for discord's main window to exist
pub fn wait_discord_window(wait_ms: u32) -> Option<isize> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(wait_ms as u64);
    loop {
        if let Some(pid) = crate::discord::find_pid() {
            if let Some(h) = main_window_of_pid(pid) {
                return Some(h);
            }
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// draw the banner INSIDE discord: a child window parented to discord's main
/// window, top center. it moves with the app and dies with it.
pub fn banner_in_discord(msg: &str, wait_ms: u32) -> Result<(), String> {
    UI.with_borrow_mut(|ui| {
        ui.mode = Mode::Banner;
        ui.msg = msg.to_string();
        ui.items = Vec::new();
        ui.font_item = make_font(-14, 600);
    });

    let parent = wait_discord_window(wait_ms).ok_or("discord window not found")?;

    let mut rc = RECT::default();
    unsafe {
        GetClientRect(parent, &mut rc);
    }
    let bw = 420;
    let bh = 40;
    let x = ((rc.right - rc.left) - bw) / 2;
    let y = 10;

    unsafe {
        let inst = GetModuleHandleW(std::ptr::null());
        let class = wide("amecord_banner");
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
            0,
            class.as_ptr(),
            std::ptr::null(),
            WS_CHILD | WS_VISIBLE,
            x, y, bw, bh,
            parent, 0, inst, std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return Err("CreateWindowExW (banner child) failed".into());
        }
        let rgn = CreateRoundRectRgn(0, 0, bw + 1, bh + 1, 16, 16);
        SetWindowRgn(hwnd, rgn, 1);
        SetWindowPos(hwnd, HWND_TOP, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        UpdateWindow(hwnd);
        SetTimer(hwnd, 1, 5_000, 0);

        let mut m: MSG = std::mem::zeroed();
        while GetMessageW(&mut m, 0, 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    Ok(())
}
