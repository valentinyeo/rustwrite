#![cfg_attr(windows, windows_subsystem = "windows")]

use std::env;
use std::io::{self, Read};
use std::process::ExitCode;

use zigwrite_rs::core::api::{
    build_request_body, call_claude, extract_response_text, resolve_base_url,
};
use zigwrite_rs::core::config::AppConfig;
use zigwrite_rs::core::state::{
    model_index_by_id, normalize_crlf, RewriteAction, UndoStack, MAX_UNDO, MODELS,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn run_self_test() -> Result<String, String> {
    let mut undo = UndoStack::new();
    for i in 0..(MAX_UNDO + 3) {
        undo.push(format!("step-{i}"));
    }
    if undo.len() != MAX_UNDO || undo.pop().as_deref() != Some("step-12") {
        return Err("undo stack check failed".to_string());
    }
    let normalized = normalize_crlf("line1\nline2\r\nline3\n");
    if normalized != "line1\r\nline2\r\nline3\r\n" || normalize_crlf(&normalized) != normalized {
        return Err("CRLF normalization failed".to_string());
    }
    let req = build_request_body(MODELS[1].api_model, "sys", "hello");
    if !req.contains("claude-sonnet") || !req.contains("hello") {
        return Err("request JSON build failed".to_string());
    }
    let sample = r#"{"content":[{"type":"text","text":"Clean text."}]}"#;
    if extract_response_text(sample)? != "Clean text." {
        return Err("response parsing failed".to_string());
    }
    Ok(format!(
        "self-test ok version={VERSION} models={}",
        MODELS.len()
    ))
}

fn run_cli_rewrite(args: &[String]) -> Result<(), String> {
    let action_str = args.get(1).ok_or(
        "Usage: rustwrite --rewrite <improve|bulletify|humanize> [--model haiku|sonnet|opus]",
    )?;
    let action =
        RewriteAction::parse(action_str).ok_or_else(|| format!("Unknown action: {action_str}"))?;

    let mut cfg = AppConfig::load();
    let mut i = 2usize;
    while i < args.len() {
        if args[i] == "--model" {
            let m = args.get(i + 1).ok_or("--model requires a value")?;
            cfg.selected_model =
                model_index_by_id(m).ok_or_else(|| format!("Unknown model: {m}"))?;
            i += 2;
        } else {
            return Err(format!("Unknown argument: {}", args[i]));
        }
    }

    let api_key = cfg
        .api_key
        .as_ref()
        .ok_or("Missing API key (set ANTHROPIC_API_KEY or config.json)")?;
    let mut input = String::new();
    io::stdin()
        .read_to_string(&mut input)
        .map_err(|e| format!("read stdin failed: {e}"))?;
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("No input text provided on stdin".to_string());
    }

    let model = MODELS[cfg.selected_model].api_model;
    let prompt = cfg.prompt_for(action);
    let base_url = resolve_base_url();
    let result = call_claude(&base_url, api_key, model, prompt, trimmed)?;
    println!("{result}");
    Ok(())
}

fn handle_cli_flags(args: &[String]) -> Option<ExitCode> {
    let first = args.first().map(String::as_str)?;
    match first {
        "--version" | "-V" => {
            println!("rustwrite {VERSION}");
            Some(ExitCode::SUCCESS)
        }
        "--help" | "-h" => {
            println!(
                "rustwrite {VERSION}\n\n\
                 Lightweight Windows AI text rewriter tray app and CLI.\n\n\
                 Flags:\n  --version\n  --help\n  --doctor\n  --self-test\n  \
                 --rewrite <improve|bulletify|humanize> [--model haiku|sonnet|opus]"
            );
            Some(ExitCode::SUCCESS)
        }
        "--doctor" => {
            let cfg = AppConfig::load();
            let platform = if cfg!(windows) {
                "windows"
            } else {
                "non-windows"
            };
            let has_key = cfg.api_key.is_some();
            let model = MODELS[cfg.selected_model].id;
            println!("ok version={VERSION} platform={platform} model={model} has_key={has_key}");
            Some(ExitCode::SUCCESS)
        }
        "--self-test" => match run_self_test() {
            Ok(msg) => {
                println!("{msg}");
                Some(ExitCode::SUCCESS)
            }
            Err(err) => {
                eprintln!("rustwrite self-test failed: {err}");
                Some(ExitCode::from(1))
            }
        },
        "--rewrite" => match run_cli_rewrite(args) {
            Ok(()) => Some(ExitCode::SUCCESS),
            Err(err) => {
                eprintln!("rustwrite rewrite error: {err}");
                Some(ExitCode::from(1))
            }
        },
        _ => None,
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = handle_cli_flags(&args) {
        return code;
    }
    eprintln!(
        "rustwrite GUI runs on Windows. Use --rewrite <action>, --self-test, or --doctor on Linux."
    );
    ExitCode::from(1)
}

#[cfg(windows)]
fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if let Some(code) = handle_cli_flags(&args) {
        return code;
    }
    win_app::run();
    ExitCode::SUCCESS
}

#[cfg(windows)]
mod win_app {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::{copy_nonoverlapping, null, null_mut};
    use std::thread;
    use std::time::Duration;

    use zigwrite_rs::core::api::{call_claude, resolve_base_url};
    use zigwrite_rs::core::config::AppConfig;
    use zigwrite_rs::core::state::{normalize_crlf, RewriteAction, UndoStack, MODELS};

    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT,
        POINT, RECT, WPARAM,
    };
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateFontW, CreateSolidBrush, DeleteObject, FillRect, InvalidateRect, SetBkColor,
        SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
        FF_DONTCARE, FW_NORMAL, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    };
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    use windows_sys::Win32::System::Memory::{
        GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
    };
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegGetValueW, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER,
        KEY_NOTIFY, KEY_READ, REG_NOTIFY_CHANGE_LAST_SET, RRF_RT_REG_DWORD,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE,
        INFINITE,
    };
    use windows_sys::Win32::UI::Controls::EM_SETSEL;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, RegisterHotKey, SendInput, SetFocus, UnregisterHotKey, INPUT, INPUT_0,
        INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, VK_C,
        VK_CONTROL, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_V, VK_Z,
    };
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
        NIM_MODIFY, NIN_SELECT, NOTIFYICONDATAW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconFromResourceEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW,
        LoadCursorW, LoadIconW, MessageBoxW, MoveWindow, PostMessageW, PostQuitMessage,
        RegisterClassExW, SendMessageW, SetForegroundWindow, SetMenuDefaultItem, ShowWindow,
        TrackPopupMenu, TranslateMessage, BN_CLICKED, BS_PUSHBUTTON, CBN_SELCHANGE,
        CBS_DROPDOWNLIST, CBS_HASSTRINGS, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CW_USEDEFAULT,
        ES_AUTOVSCROLL, ES_LEFT, ES_MULTILINE, ES_WANTRETURN, HICON, IDC_ARROW, MB_ICONINFORMATION,
        MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MINMAXINFO, MSG, SW_HIDE,
        SW_RESTORE, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COMMAND,
        WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORLISTBOX, WM_CTLCOLORSTATIC, WM_DESTROY,
        WM_ERASEBKGND, WM_GETMINMAXINFO, WM_GETTEXT, WM_GETTEXTLENGTH, WM_HOTKEY, WM_KEYDOWN,
        WM_LBUTTONDBLCLK, WM_RBUTTONUP, WM_SETFONT, WM_SETTEXT, WM_SIZE, WNDCLASSEXW, WS_CHILD,
        WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    #[link(name = "uxtheme")]
    extern "system" {
        fn SetWindowTheme(
            hwnd: HWND,
            psz_sub_app_name: *const u16,
            psz_sub_id_list: *const u16,
        ) -> i32;
    }

    const CF_UNICODETEXT: u32 = 13;
    const WAIT_OBJECT_0: u32 = 0;
    const SS_LEFT: u32 = 0;
    const SS_CENTERIMAGE: u32 = 0x0200;

    const WM_TRAYICON: u32 = WM_APP + 1;
    const WM_API_COMPLETE: u32 = WM_APP + 2;
    const WM_THEME_CHANGED: u32 = WM_APP + 3;
    const WM_SHOW_SIGNAL: u32 = WM_APP + 4;

    const HOTKEY_ID: i32 = 1;
    const TRAY_ID: u32 = 1;

    const IDC_EDIT: usize = 100;
    const IDC_STATUS: usize = 101;
    const IDC_MODEL_COMBO: usize = 102;
    const IDC_IMPROVE_BTN: usize = 103;
    const IDC_BULLETIFY_BTN: usize = 104;
    const IDC_HUMANIZE_BTN: usize = 105;
    const IDC_COPY_BTN: usize = 106;
    const IDC_PASTE_BTN: usize = 107;

    const IDM_OPEN: usize = 1001;
    const IDM_MODEL_HAIKU: usize = 1010;
    const IDM_MODEL_SONNET: usize = 1011;
    const IDM_MODEL_OPUS: usize = 1012;
    const IDM_EDIT_IMPROVE: usize = 1020;
    const IDM_EDIT_BULLETIFY: usize = 1021;
    const IDM_EDIT_HUMANIZE: usize = 1022;
    const IDM_RESTART: usize = 1030;
    const IDM_QUIT: usize = 1031;

    const MARGIN: i32 = 8;
    const BTN_HEIGHT: i32 = 30;
    const BTN_WIDTH: i32 = 100;
    const COMBO_WIDTH: i32 = 120;
    const STATUS_HEIGHT: i32 = 20;

    const TRAY_WHITE_PNG: &[u8] = include_bytes!("assets/tray_white_256.png");
    const TRAY_BLACK_PNG: &[u8] = include_bytes!("assets/tray_black_256.png");

    const fn rgb(r: u8, g: u8, b: u8) -> u32 {
        (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
    }

    const DARK_BG: u32 = rgb(32, 32, 32);
    const DARK_EDIT_BG: u32 = rgb(24, 24, 24);
    const DARK_FG: u32 = rgb(255, 255, 255);
    const DARK_STATUS_FG: u32 = rgb(160, 160, 160);

    const LIGHT_BG: u32 = rgb(243, 243, 243);
    const LIGHT_EDIT_BG: u32 = rgb(255, 255, 255);
    const LIGHT_FG: u32 = rgb(26, 26, 26);
    const LIGHT_STATUS_FG: u32 = rgb(100, 100, 100);

    struct ApiOutcome {
        result: Result<String, String>,
    }

    struct AppState {
        hinstance: HINSTANCE,
        main_hwnd: HWND,
        edit_hwnd: HWND,
        status_hwnd: HWND,
        model_combo_hwnd: HWND,
        improve_btn_hwnd: HWND,
        bulletify_btn_hwnd: HWND,
        humanize_btn_hwnd: HWND,
        copy_btn_hwnd: HWND,
        paste_btn_hwnd: HWND,
        ui_font: HFONT,
        is_dark_mode: bool,
        bg_brush: HBRUSH,
        edit_brush: HBRUSH,
        tray_icon_added: bool,
        tray_icon_white: HICON,
        tray_icon_black: HICON,
        config: AppConfig,
        api_busy: bool,
        undo: UndoStack,
    }

    thread_local! {
        static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
    }

    fn with_app<R>(f: impl FnOnce(&mut AppState) -> R) -> Option<R> {
        APP.with(|cell| {
            let mut b = cell.try_borrow_mut().ok()?;
            b.as_mut().map(f)
        })
    }

    unsafe fn show_window_outer() {
        let handles = with_app(|app| {
            if let Some(clip) = clipboard_get_text() {
                app.set_edit_text(&clip);
            }
            app.undo.clear();
            app.set_status("");
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetClientRect(app.main_hwnd, &mut rc);
            app.layout(rc.right - rc.left, rc.bottom - rc.top);
            (app.main_hwnd, app.edit_hwnd)
        });
        if let Some((main_hwnd, edit_hwnd)) = handles {
            ShowWindow(main_hwnd, SW_RESTORE);
            SetForegroundWindow(main_hwnd);
            SetFocus(edit_hwnd);
            SendMessageW(edit_hwnd, EM_SETSEL, 0, -1);
            InvalidateRect(main_hwnd, null(), 1);
        }
    }

    unsafe fn copy_and_hide_outer() {
        let main_hwnd = with_app(|app| {
            if let Some(text) = app.get_edit_text() {
                clipboard_set_text(&text);
            }
            app.main_hwnd
        });
        if let Some(hwnd) = main_hwnd {
            ShowWindow(hwnd, SW_HIDE);
        }
    }

    unsafe fn paste_and_close_outer() {
        let main_hwnd = with_app(|app| {
            if let Some(text) = app.get_edit_text() {
                clipboard_set_text(&text);
            }
            app.main_hwnd
        });
        if let Some(hwnd) = main_hwnd {
            ShowWindow(hwnd, SW_HIDE);
            simulate_paste();
        }
    }

    unsafe fn show_tray_menu_outer() {
        let Some((main_hwnd, selected_model)) =
            with_app(|app| (app.main_hwnd, app.config.selected_model))
        else {
            return;
        };
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let hdr = to_wide(&format!("RustWrite v{}", env!("CARGO_PKG_VERSION")));
        AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, hdr.as_ptr());
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let open_lbl = to_wide("Open RustWrite");
        AppendMenuW(menu, MF_STRING, IDM_OPEN, open_lbl.as_ptr());
        SetMenuDefaultItem(menu, IDM_OPEN as u32, 0);
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let ids = [IDM_MODEL_HAIKU, IDM_MODEL_SONNET, IDM_MODEL_OPUS];
        for (idx, model) in MODELS.iter().enumerate() {
            let flags = MF_STRING | if selected_model == idx { MF_CHECKED } else { 0 };
            let lbl = to_wide(model.label);
            AppendMenuW(menu, flags, ids[idx], lbl.as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());

        let submenu = CreatePopupMenu();
        if !submenu.is_null() {
            let p1 = to_wide("Improve Prompt");
            let p2 = to_wide("Bulletify Prompt");
            let p3 = to_wide("Humanize Prompt");
            AppendMenuW(submenu, MF_STRING, IDM_EDIT_IMPROVE, p1.as_ptr());
            AppendMenuW(submenu, MF_STRING, IDM_EDIT_BULLETIFY, p2.as_ptr());
            AppendMenuW(submenu, MF_STRING, IDM_EDIT_HUMANIZE, p3.as_ptr());
            let edit_lbl = to_wide("Edit Prompts");
            AppendMenuW(
                menu,
                MF_POPUP | MF_STRING,
                submenu as usize,
                edit_lbl.as_ptr(),
            );
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
        }

        let restart_lbl = to_wide("Restart");
        let quit_lbl = to_wide("Quit");
        AppendMenuW(menu, MF_STRING, IDM_RESTART, restart_lbl.as_ptr());
        AppendMenuW(menu, MF_STRING, IDM_QUIT, quit_lbl.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(main_hwnd);
        TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            pt.x,
            pt.y,
            0,
            main_hwnd,
            null(),
        );
        DestroyMenu(menu);
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    unsafe fn is_light_theme() -> bool {
        let mut hkey: HKEY = null_mut();
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut value: u32 = 0;
        let mut size: u32 = size_of::<u32>() as u32;
        let val_name = to_wide("AppsUseLightTheme");
        let rc = RegGetValueW(
            hkey,
            null(),
            val_name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast::<c_void>(),
            &mut size,
        );
        RegCloseKey(hkey);
        rc == 0 && value == 1
    }

    unsafe fn is_taskbar_dark() -> bool {
        let mut hkey: HKEY = null_mut();
        let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return true;
        }
        let mut value: u32 = 0;
        let mut size: u32 = size_of::<u32>() as u32;
        let val_name = to_wide("SystemUsesLightTheme");
        let rc = RegGetValueW(
            hkey,
            null(),
            val_name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast::<c_void>(),
            &mut size,
        );
        RegCloseKey(hkey);
        rc != 0 || value == 0
    }

    unsafe fn apply_dark_title_bar(hwnd: HWND, dark_mode: bool) {
        let val: u32 = u32::from(dark_mode);
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&val as *const u32).cast::<c_void>(),
            size_of::<u32>() as u32,
        );
    }

    impl AppState {
        fn bg_color(&self) -> u32 {
            if self.is_dark_mode {
                DARK_BG
            } else {
                LIGHT_BG
            }
        }

        fn edit_bg_color(&self) -> u32 {
            if self.is_dark_mode {
                DARK_EDIT_BG
            } else {
                LIGHT_EDIT_BG
            }
        }

        fn fg_color(&self) -> u32 {
            if self.is_dark_mode {
                DARK_FG
            } else {
                LIGHT_FG
            }
        }

        fn status_fg_color(&self) -> u32 {
            if self.is_dark_mode {
                DARK_STATUS_FG
            } else {
                LIGHT_STATUS_FG
            }
        }

        unsafe fn update_brushes(&mut self) {
            if !self.bg_brush.is_null() {
                DeleteObject(self.bg_brush.cast::<c_void>());
            }
            if !self.edit_brush.is_null() {
                DeleteObject(self.edit_brush.cast::<c_void>());
            }
            self.bg_brush = CreateSolidBrush(self.bg_color());
            self.edit_brush = CreateSolidBrush(self.edit_bg_color());
        }

        unsafe fn apply_control_themes(&self) {
            let cfd = to_wide(if self.is_dark_mode {
                "DarkMode_CFD"
            } else {
                ""
            });
            let explorer = to_wide(if self.is_dark_mode {
                "DarkMode_Explorer"
            } else {
                ""
            });
            for h in [
                self.model_combo_hwnd,
                self.improve_btn_hwnd,
                self.bulletify_btn_hwnd,
                self.humanize_btn_hwnd,
                self.copy_btn_hwnd,
                self.paste_btn_hwnd,
            ] {
                if !h.is_null() {
                    SetWindowTheme(h, cfd.as_ptr(), null());
                }
            }
            if !self.edit_hwnd.is_null() {
                SetWindowTheme(self.edit_hwnd, explorer.as_ptr(), null());
            }
        }

        unsafe fn current_tray_icon(&self) -> HICON {
            if is_taskbar_dark() {
                self.tray_icon_white
            } else {
                self.tray_icon_black
            }
        }

        unsafe fn add_tray_icon(&mut self) {
            self.tray_icon_white = CreateIconFromResourceEx(
                TRAY_WHITE_PNG.as_ptr(),
                TRAY_WHITE_PNG.len() as u32,
                1,
                0x0003_0000,
                16,
                16,
                0,
            );
            self.tray_icon_black = CreateIconFromResourceEx(
                TRAY_BLACK_PNG.as_ptr(),
                TRAY_BLACK_PNG.len() as u32,
                1,
                0x0003_0000,
                16,
                16,
                0,
            );

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.main_hwnd;
            nid.uID = TRAY_ID;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_TRAYICON;
            nid.hIcon = self.current_tray_icon();

            let tip = to_wide("RustWrite - Press Ctrl+Alt+Z");
            let n = tip.len().min(nid.szTip.len());
            nid.szTip[..n].copy_from_slice(&tip[..n]);

            Shell_NotifyIconW(NIM_ADD, &nid);
            self.tray_icon_added = true;
        }

        unsafe fn update_tray_icon(&self) {
            if !self.tray_icon_added {
                return;
            }
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.main_hwnd;
            nid.uID = TRAY_ID;
            nid.uFlags = NIF_ICON;
            nid.hIcon = self.current_tray_icon();
            Shell_NotifyIconW(NIM_MODIFY, &nid);
        }

        unsafe fn remove_tray_icon(&mut self) {
            if !self.tray_icon_added {
                return;
            }
            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.main_hwnd;
            nid.uID = TRAY_ID;
            Shell_NotifyIconW(NIM_DELETE, &nid);
            self.tray_icon_added = false;
        }

        unsafe fn set_status(&self, text: &str) {
            if self.status_hwnd.is_null() {
                return;
            }
            let w = to_wide(text);
            SendMessageW(self.status_hwnd, WM_SETTEXT, 0, w.as_ptr() as LPARAM);
        }

        unsafe fn set_edit_text(&self, text: &str) {
            if self.edit_hwnd.is_null() {
                return;
            }
            let normalized = normalize_crlf(text);
            let w = to_wide(&normalized);
            SendMessageW(self.edit_hwnd, WM_SETTEXT, 0, w.as_ptr() as LPARAM);
        }

        unsafe fn get_edit_text(&self) -> Option<String> {
            if self.edit_hwnd.is_null() {
                return None;
            }
            let len = SendMessageW(self.edit_hwnd, WM_GETTEXTLENGTH, 0, 0);
            if len <= 0 {
                return None;
            }
            let mut buf = vec![0u16; (len as usize) + 1];
            let got = SendMessageW(
                self.edit_hwnd,
                WM_GETTEXT,
                buf.len(),
                buf.as_mut_ptr() as LPARAM,
            );
            if got <= 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&buf[..got as usize]))
        }

        unsafe fn layout(&self, width: i32, height: i32) {
            let paste_w = BTN_WIDTH + 20;
            let copy_x = width - MARGIN - paste_w - MARGIN - BTN_WIDTH;
            let paste_x = width - MARGIN - paste_w;

            MoveWindow(self.model_combo_hwnd, MARGIN, MARGIN, COMBO_WIDTH, 200, 1);
            MoveWindow(self.copy_btn_hwnd, copy_x, MARGIN, BTN_WIDTH, BTN_HEIGHT, 1);
            MoveWindow(self.paste_btn_hwnd, paste_x, MARGIN, paste_w, BTN_HEIGHT, 1);

            let bottom_y = height - MARGIN - BTN_HEIGHT;
            MoveWindow(
                self.improve_btn_hwnd,
                MARGIN,
                bottom_y,
                BTN_WIDTH,
                BTN_HEIGHT,
                1,
            );
            MoveWindow(
                self.bulletify_btn_hwnd,
                MARGIN + BTN_WIDTH + MARGIN,
                bottom_y,
                BTN_WIDTH,
                BTN_HEIGHT,
                1,
            );
            MoveWindow(
                self.humanize_btn_hwnd,
                MARGIN + (BTN_WIDTH + MARGIN) * 2,
                bottom_y,
                BTN_WIDTH,
                BTN_HEIGHT,
                1,
            );
            let status_x = MARGIN + (BTN_WIDTH + MARGIN) * 3;
            MoveWindow(
                self.status_hwnd,
                status_x,
                bottom_y + 5,
                (width - status_x - MARGIN).max(40),
                STATUS_HEIGHT,
                1,
            );

            let edit_top = MARGIN + BTN_HEIGHT + MARGIN;
            let edit_h = (bottom_y - MARGIN - edit_top).max(40);
            MoveWindow(
                self.edit_hwnd,
                MARGIN,
                edit_top,
                (width - MARGIN * 2).max(100),
                edit_h,
                1,
            );
        }

        unsafe fn start_rewrite(&mut self, action: RewriteAction) {
            if self.api_busy {
                return;
            }
            let Some(api_key) = self.config.api_key.clone() else {
                self.set_status("Error: No API key configured");
                return;
            };
            let Some(text) = self.get_edit_text() else {
                self.set_status("No text to process");
                return;
            };

            self.api_busy = true;
            self.set_status(action.status_label());
            self.undo.push(text.clone());

            let prompt = self.config.prompt_for(action).to_string();
            let model = MODELS[self.config.selected_model].api_model.to_string();
            let base_url = resolve_base_url();
            let hwnd_val = self.main_hwnd as usize;

            thread::spawn(move || {
                let result = call_claude(&base_url, &api_key, &model, &prompt, &text);
                let boxed = Box::into_raw(Box::new(ApiOutcome { result }));
                PostMessageW(hwnd_val as HWND, WM_API_COMPLETE, 0, boxed as LPARAM);
            });
        }

        unsafe fn open_prompt_file(&self, filename: &str) {
            let Some(dir) = &self.config.config_dir else {
                return;
            };
            let path = dir.join("prompts").join(filename);
            let open_w = to_wide("open");
            let path_w = to_wide(&path.to_string_lossy());
            ShellExecuteW(
                null_mut(),
                open_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            );
        }

        unsafe fn handle_menu_command(&mut self, cmd: usize) {
            match cmd {
                IDM_MODEL_HAIKU | IDM_MODEL_SONNET | IDM_MODEL_OPUS => {
                    let idx = cmd - IDM_MODEL_HAIKU;
                    self.config.selected_model = idx;
                    SendMessageW(self.model_combo_hwnd, CB_SETCURSEL, idx, 0);
                    let _ = self.config.save_model_selection();
                }
                IDM_EDIT_IMPROVE => self.open_prompt_file("improve.txt"),
                IDM_EDIT_BULLETIFY => self.open_prompt_file("bulletify.txt"),
                IDM_EDIT_HUMANIZE => self.open_prompt_file("humanize.txt"),
                IDM_RESTART => {
                    self.remove_tray_icon();
                    let mut buf = [0u16; 512];
                    let len = GetModuleFileNameW(null_mut(), buf.as_mut_ptr(), buf.len() as u32);
                    if len > 0 {
                        let open_w = to_wide("open");
                        ShellExecuteW(
                            null_mut(),
                            open_w.as_ptr(),
                            buf.as_ptr(),
                            null(),
                            null(),
                            SW_SHOWNORMAL,
                        );
                    }
                    PostQuitMessage(0);
                }
                IDM_QUIT => {
                    self.remove_tray_icon();
                    PostQuitMessage(0);
                }
                _ => {}
            }
        }
    }

    unsafe fn clipboard_get_text() -> Option<String> {
        if OpenClipboard(null_mut()) == 0 {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let out = String::from_utf16_lossy(slice);
            GlobalUnlock(handle);
            Some(out)
        })();
        CloseClipboard();
        result
    }

    unsafe fn clipboard_set_text(text: &str) -> bool {
        let wide = to_wide(text);
        let bytes = wide.len() * size_of::<u16>();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if hmem.is_null() {
            return false;
        }
        let dest = GlobalLock(hmem) as *mut u16;
        if dest.is_null() {
            GlobalFree(hmem);
            return false;
        }
        copy_nonoverlapping(wide.as_ptr(), dest, wide.len());
        GlobalUnlock(hmem);

        if OpenClipboard(null_mut()) == 0 {
            GlobalFree(hmem);
            return false;
        }
        EmptyClipboard();
        let ok = !SetClipboardData(CF_UNICODETEXT, hmem).is_null();
        if !ok {
            GlobalFree(hmem);
        }
        CloseClipboard();
        ok
    }

    unsafe fn simulate_paste() {
        thread::sleep(Duration::from_millis(100));
        let make_key = |vk: u16, flags: u32| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        let inputs = [
            make_key(VK_CONTROL, 0),
            make_key(VK_V, 0),
            make_key(VK_V, KEYEVENTF_KEYUP),
            make_key(VK_CONTROL, KEYEVENTF_KEYUP),
        ];
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        );
    }

    unsafe extern "system" fn edit_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid: usize,
        _ref_data: usize,
    ) -> LRESULT {
        if msg == WM_KEYDOWN {
            let ctrl = (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0;
            let shift = (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0;
            let key = wparam as u16;
            if key == VK_ESCAPE {
                if let Some(main_hwnd) = with_app(|app| app.main_hwnd) {
                    ShowWindow(main_hwnd, SW_HIDE);
                }
                return 0;
            }
            if key == VK_RETURN && ctrl {
                with_app(|app| app.start_rewrite(RewriteAction::Improve));
                return 0;
            }
            if key == VK_C && ctrl && shift {
                copy_and_hide_outer();
                return 0;
            }
            if key == VK_V && ctrl && shift {
                paste_and_close_outer();
                return 0;
            }
            if key == VK_Z && ctrl && !shift {
                with_app(|app| {
                    if let Some(prev) = app.undo.pop() {
                        app.set_edit_text(&prev);
                        app.set_status("Undone");
                    }
                });
                return 0;
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_ERASEBKGND => {
                let handled = with_app(|app| {
                    if app.bg_brush.is_null() {
                        return false;
                    }
                    let hdc = wparam as HDC;
                    let mut rc = RECT {
                        left: 0,
                        top: 0,
                        right: 0,
                        bottom: 0,
                    };
                    GetClientRect(hwnd, &mut rc);
                    FillRect(hdc, &rc, app.bg_brush);
                    true
                })
                .unwrap_or(false);
                if handled {
                    return 1;
                }
            }
            WM_SIZE => {
                let width = (lparam as usize & 0xFFFF) as u16 as i16 as i32;
                let height = ((lparam as usize >> 16) & 0xFFFF) as u16 as i16 as i32;
                with_app(|app| app.layout(width, height));
                return 0;
            }
            WM_GETMINMAXINFO => {
                let mmi = lparam as *mut MINMAXINFO;
                if !mmi.is_null() {
                    (*mmi).ptMinTrackSize.x = 500;
                    (*mmi).ptMinTrackSize.y = 250;
                }
                return 0;
            }
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
                return 0;
            }
            WM_DESTROY => {
                with_app(|app| app.remove_tray_icon());
                PostQuitMessage(0);
                return 0;
            }
            WM_COMMAND => {
                let id = wparam & 0xFFFF;
                let notif = ((wparam >> 16) & 0xFFFF) as u32;
                match id {
                    IDC_IMPROVE_BTN if notif == BN_CLICKED => {
                        with_app(|app| app.start_rewrite(RewriteAction::Improve));
                    }
                    IDC_BULLETIFY_BTN if notif == BN_CLICKED => {
                        with_app(|app| app.start_rewrite(RewriteAction::Bulletify));
                    }
                    IDC_HUMANIZE_BTN if notif == BN_CLICKED => {
                        with_app(|app| app.start_rewrite(RewriteAction::Humanize));
                    }
                    IDC_COPY_BTN if notif == BN_CLICKED => copy_and_hide_outer(),
                    IDC_PASTE_BTN if notif == BN_CLICKED => paste_and_close_outer(),
                    IDC_MODEL_COMBO if notif == CBN_SELCHANGE => {
                        with_app(|app| {
                            let sel = SendMessageW(app.model_combo_hwnd, CB_GETCURSEL, 0, 0);
                            if sel >= 0 && (sel as usize) < MODELS.len() {
                                app.config.selected_model = sel as usize;
                                let _ = app.config.save_model_selection();
                            }
                        });
                    }
                    IDM_OPEN => show_window_outer(),
                    _ => {
                        with_app(|app| app.handle_menu_command(id));
                    }
                }
                return 0;
            }
            WM_HOTKEY | WM_SHOW_SIGNAL => {
                show_window_outer();
                return 0;
            }
            WM_TRAYICON => {
                let event = (lparam as usize & 0xFFFF) as u32;
                match event {
                    WM_RBUTTONUP => show_tray_menu_outer(),
                    WM_LBUTTONDBLCLK | NIN_SELECT => show_window_outer(),
                    _ => {}
                }
                return 0;
            }
            WM_API_COMPLETE => {
                let ptr = lparam as *mut ApiOutcome;
                if !ptr.is_null() {
                    let outcome = Box::from_raw(ptr);
                    with_app(|app| {
                        app.api_busy = false;
                        match outcome.result {
                            Ok(text) => {
                                app.set_edit_text(&text);
                                app.set_status("Done!");
                            }
                            Err(err) => {
                                app.set_status(&format!("Error: {err}"));
                            }
                        }
                    });
                }
                return 0;
            }
            WM_THEME_CHANGED => {
                with_app(|app| {
                    let dark = !is_light_theme();
                    if dark != app.is_dark_mode {
                        app.is_dark_mode = dark;
                        apply_dark_title_bar(app.main_hwnd, dark);
                        app.update_brushes();
                        app.apply_control_themes();
                        InvalidateRect(app.main_hwnd, null(), 1);
                        app.update_tray_icon();
                    }
                });
                return 0;
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
                let hdc = wparam as HDC;
                if let Some(brush) = with_app(|app| {
                    SetTextColor(hdc, app.fg_color());
                    SetBkColor(hdc, app.edit_bg_color());
                    app.edit_brush as LRESULT
                }) {
                    return brush;
                }
            }
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as HDC;
                if let Some(brush) = with_app(|app| {
                    SetTextColor(hdc, app.status_fg_color());
                    SetBkColor(hdc, app.bg_color());
                    app.bg_brush as LRESULT
                }) {
                    return brush;
                }
            }
            WM_CTLCOLORBTN => {
                if let Some(brush) = with_app(|app| app.bg_brush as LRESULT) {
                    return brush;
                }
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }

    pub fn run() {
        unsafe {
            let hinstance = GetModuleHandleW(null());
            let mutex_name = to_wide("Local\\RustWriteSingleInstance");
            let event_name = to_wide("Local\\RustWriteShowWindow");

            let mutex = CreateMutexW(null(), 0, mutex_name.as_ptr());
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let existing = OpenEventW(EVENT_MODIFY_STATE, 0, event_name.as_ptr());
                if !existing.is_null() {
                    SetEvent(existing);
                    CloseHandle(existing);
                }
                if !mutex.is_null() {
                    CloseHandle(mutex);
                }
                return;
            }

            let event = CreateEventW(null(), 0, 0, event_name.as_ptr());
            let config = AppConfig::load();

            let class_name = to_wide("RustWriteWindow");
            let title = to_wide("RustWrite");
            let app_icon = LoadIconW(hinstance, std::ptr::without_provenance::<u16>(1));
            let wc = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: 0,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: app_icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: app_icon,
            };
            if RegisterClassExW(&wc) == 0 {
                return;
            }

            let main_hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                720,
                400,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            );
            if main_hwnd.is_null() {
                let msg = to_wide("Failed to create window");
                let cap = to_wide("RustWrite");
                MessageBoxW(null_mut(), msg.as_ptr(), cap.as_ptr(), MB_ICONINFORMATION);
                return;
            }

            let is_dark = !is_light_theme();
            apply_dark_title_bar(main_hwnd, is_dark);

            let font_name = to_wide("Segoe UI");
            let ui_font = CreateFontW(
                -16,
                0,
                0,
                0,
                FW_NORMAL as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                (DEFAULT_PITCH | FF_DONTCARE) as u32,
                font_name.as_ptr(),
            );

            let combo_cls = to_wide("COMBOBOX");
            let btn_cls = to_wide("BUTTON");
            let edit_cls = to_wide("EDIT");
            let static_cls = to_wide("STATIC");
            let empty_w = to_wide("");

            let model_combo_hwnd = CreateWindowExW(
                0,
                combo_cls.as_ptr(),
                empty_w.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | CBS_DROPDOWNLIST as u32
                    | CBS_HASSTRINGS as u32,
                MARGIN,
                MARGIN,
                COMBO_WIDTH,
                200,
                main_hwnd,
                IDC_MODEL_COMBO as _,
                hinstance,
                null(),
            );
            for model in &MODELS {
                let lbl = to_wide(model.label);
                SendMessageW(model_combo_hwnd, CB_ADDSTRING, 0, lbl.as_ptr() as LPARAM);
            }
            SendMessageW(model_combo_hwnd, CB_SETCURSEL, config.selected_model, 0);

            let copy_lbl = to_wide("Copy");
            let copy_btn_hwnd = CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                copy_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                0,
                MARGIN,
                BTN_WIDTH,
                BTN_HEIGHT,
                main_hwnd,
                IDC_COPY_BTN as _,
                hinstance,
                null(),
            );

            let paste_lbl = to_wide("Paste && Close");
            let paste_btn_hwnd = CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                paste_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                0,
                MARGIN,
                BTN_WIDTH + 20,
                BTN_HEIGHT,
                main_hwnd,
                IDC_PASTE_BTN as _,
                hinstance,
                null(),
            );

            let edit_hwnd = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                edit_cls.as_ptr(),
                empty_w.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | WS_TABSTOP
                    | ES_MULTILINE as u32
                    | ES_AUTOVSCROLL as u32
                    | ES_WANTRETURN as u32
                    | ES_LEFT as u32,
                MARGIN,
                MARGIN + BTN_HEIGHT + MARGIN,
                700,
                300,
                main_hwnd,
                IDC_EDIT as _,
                hinstance,
                null(),
            );
            SetWindowSubclass(edit_hwnd, Some(edit_subclass_proc), 1, 0);

            let status_hwnd = CreateWindowExW(
                0,
                static_cls.as_ptr(),
                empty_w.as_ptr(),
                WS_CHILD | WS_VISIBLE | SS_LEFT | SS_CENTERIMAGE,
                MARGIN,
                0,
                400,
                STATUS_HEIGHT,
                main_hwnd,
                IDC_STATUS as _,
                hinstance,
                null(),
            );

            let imp_lbl = to_wide("Improve");
            let improve_btn_hwnd = CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                imp_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                MARGIN,
                0,
                BTN_WIDTH,
                BTN_HEIGHT,
                main_hwnd,
                IDC_IMPROVE_BTN as _,
                hinstance,
                null(),
            );

            let bul_lbl = to_wide("Bulletify");
            let bulletify_btn_hwnd = CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                bul_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                MARGIN + BTN_WIDTH + MARGIN,
                0,
                BTN_WIDTH,
                BTN_HEIGHT,
                main_hwnd,
                IDC_BULLETIFY_BTN as _,
                hinstance,
                null(),
            );

            let hum_lbl = to_wide("Humanize");
            let humanize_btn_hwnd = CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                hum_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                MARGIN + (BTN_WIDTH + MARGIN) * 2,
                0,
                BTN_WIDTH,
                BTN_HEIGHT,
                main_hwnd,
                IDC_HUMANIZE_BTN as _,
                hinstance,
                null(),
            );

            for h in [
                model_combo_hwnd,
                copy_btn_hwnd,
                paste_btn_hwnd,
                edit_hwnd,
                status_hwnd,
                improve_btn_hwnd,
                bulletify_btn_hwnd,
                humanize_btn_hwnd,
            ] {
                SendMessageW(h, WM_SETFONT, ui_font as usize, 1);
            }

            let mut state = AppState {
                hinstance,
                main_hwnd,
                edit_hwnd,
                status_hwnd,
                model_combo_hwnd,
                improve_btn_hwnd,
                bulletify_btn_hwnd,
                humanize_btn_hwnd,
                copy_btn_hwnd,
                paste_btn_hwnd,
                ui_font,
                is_dark_mode: is_dark,
                bg_brush: null_mut(),
                edit_brush: null_mut(),
                tray_icon_added: false,
                tray_icon_white: null_mut(),
                tray_icon_black: null_mut(),
                config,
                api_busy: false,
                undo: UndoStack::new(),
            };
            state.update_brushes();
            state.apply_control_themes();
            let mut init_rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetClientRect(main_hwnd, &mut init_rc);
            state.layout(init_rc.right - init_rc.left, init_rc.bottom - init_rc.top);
            state.add_tray_icon();

            let _ = state.hinstance;
            APP.with(|cell| {
                *cell.borrow_mut() = Some(state);
            });

            RegisterHotKey(
                main_hwnd,
                HOTKEY_ID,
                MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
                VK_Z as u32,
            );

            if !event.is_null() {
                let ev_addr = event as usize;
                let hwnd_addr = main_hwnd as usize;
                thread::spawn(move || loop {
                    if WaitForSingleObject(ev_addr as HANDLE, INFINITE) == WAIT_OBJECT_0 {
                        PostMessageW(hwnd_addr as HWND, WM_SHOW_SIGNAL, 0, 0);
                    }
                });
            }

            let hwnd_addr = main_hwnd as usize;
            thread::spawn(move || {
                let subkey =
                    to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
                let mut hkey: HKEY = null_mut();
                if RegOpenKeyExW(
                    HKEY_CURRENT_USER,
                    subkey.as_ptr(),
                    0,
                    KEY_READ | KEY_NOTIFY,
                    &mut hkey,
                ) != 0
                {
                    return;
                }
                loop {
                    if RegNotifyChangeKeyValue(hkey, 0, REG_NOTIFY_CHANGE_LAST_SET, null_mut(), 0)
                        != 0
                    {
                        break;
                    }
                    PostMessageW(hwnd_addr as HWND, WM_THEME_CHANGED, 0, 0);
                }
                RegCloseKey(hkey);
            });

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            UnregisterHotKey(main_hwnd, HOTKEY_ID);
            with_app(|app| {
                app.remove_tray_icon();
                if !app.tray_icon_white.is_null() {
                    DestroyIcon(app.tray_icon_white);
                }
                if !app.tray_icon_black.is_null() {
                    DestroyIcon(app.tray_icon_black);
                }
                if !app.bg_brush.is_null() {
                    DeleteObject(app.bg_brush.cast::<c_void>());
                }
                if !app.edit_brush.is_null() {
                    DeleteObject(app.edit_brush.cast::<c_void>());
                }
                if !app.ui_font.is_null() {
                    DeleteObject(app.ui_font.cast::<c_void>());
                }
            });
            if !event.is_null() {
                CloseHandle(event);
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
        }
    }
}
