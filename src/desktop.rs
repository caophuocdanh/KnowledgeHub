use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateFontW, DeleteObject, GetSysColor, GetSysColorBrush, SetBkColor,
    SetBkMode, SetTextColor, UpdateWindow, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, COLOR_BTNFACE,
    COLOR_WINDOWTEXT, DEFAULT_CHARSET, DEFAULT_PITCH, FF_DONTCARE, FW_NORMAL, HFONT, OPAQUE,
    OUT_DEFAULT_PRECIS,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::UI::Controls::{
    InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::autostart;
use crate::db::{DbManager, DbStats};
use crate::server::{ServerController, ServerStatus};
use crate::utils::{
    format_http_url, generate_app_icon_rgba, generate_app_icon_rgba_sized, is_valid_server_port,
};

// Control IDs
const ID_BTN_OPEN_WEB: i32 = 101;
const ID_BTN_COPY_LAN: i32 = 102;
const ID_EDIT_PORT: i32 = 103;
const ID_BTN_APPLY_PORT: i32 = 104;
const ID_CHK_AUTOSTART: i32 = 105;
const ID_BTN_BACKUP: i32 = 106;
const ID_BTN_RESTORE: i32 = 107;
const ID_BTN_OPEN_DATA: i32 = 108;
const ID_EDIT_USER: i32 = 109;
const ID_EDIT_PASS: i32 = 110;
const ID_EDIT_CONFIRM: i32 = 111;
const ID_BTN_CHANGE_PASS: i32 = 112;
const ID_BTN_MINIMIZE: i32 = 113;
const ID_BTN_QUIT: i32 = 114;

const TIMER_ID: usize = 1;
const BST_UNCHECKED_VAL: usize = 0;
const BST_CHECKED_VAL: usize = 1;
const SS_CENTERIMAGE: u32 = 0x00000200;
const SS_ENDELLIPSIS: u32 = 0x00004000;

enum UiMsg {
    Stats(DbStats),
    ServerStatus(ServerStatus),
    PortApplied(u16),
    StatusOk(String),
    StatusErr(String),
}

struct AppStateWin {
    db: DbManager,
    server_ctrl: ServerController,
    rt: Arc<tokio::runtime::Runtime>,
    current_port: u16,
    lan_ip: Option<String>,
    tx: Sender<UiMsg>,
    rx: Receiver<UiMsg>,
    last_refresh: Instant,

    hwnd: HWND,
    h_status_server: HWND,
    h_edit_local: HWND,
    h_edit_lan: HWND,
    h_edit_port: HWND,
    h_chk_autostart: HWND,
    h_label_db_stats: HWND,
    h_edit_user: HWND,
    h_edit_pass: HWND,
    h_edit_confirm: HWND,
    h_label_msg: HWND,
    h_font: HFONT,
    h_icon_big: HICON,
    h_icon_small: HICON,

    _tray: Option<TrayIcon>,
    menu_open_id: MenuId,
    menu_web_id: MenuId,
    menu_quit_id: MenuId,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[repr(C)]
struct ActCtxW {
    cb_size: u32,
    dw_flags: u32,
    lp_source: *const u16,
    w_processor_architecture: u16,
    w_lang_id: u16,
    lp_assembly_directory: *const u16,
    lp_resource_name: *const u16,
    lp_application_name: *const u16,
    h_module: isize,
}

extern "system" {
    fn CreateActCtxW(p_act_ctx: *const ActCtxW) -> isize;
    fn ActivateActCtx(h_act_ctx: isize, lp_cookie: *mut usize) -> i32;
}

unsafe fn enable_visual_styles() {
    let source = to_wide("shell32.dll");
    let ctx = ActCtxW {
        cb_size: std::mem::size_of::<ActCtxW>() as u32,
        dw_flags: 0x00000008, // ACTCTX_FLAG_RESOURCE_NAME_VALID
        lp_source: source.as_ptr(),
        w_processor_architecture: 0,
        w_lang_id: 0,
        lp_assembly_directory: null(),
        lp_resource_name: 124usize as *const u16, // MAKEINTRESOURCEW(124)
        lp_application_name: null(),
        h_module: 0,
    };
    let handle = CreateActCtxW(&ctx);
    if handle != -1 {
        let mut cookie: usize = 0;
        let _ = ActivateActCtx(handle, &mut cookie);
    }
}

unsafe fn set_text(hwnd: HWND, s: &str) {
    let w = to_wide(s);
    SetWindowTextW(hwnd, w.as_ptr());
}

unsafe fn get_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len + 1) as usize];
    let copied = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
    String::from_utf16_lossy(&buf[..copied as usize])
}

unsafe fn copy_to_clipboard(hwnd: HWND, text: &str) {
    if OpenClipboard(hwnd) != 0 {
        EmptyClipboard();
        let wide = to_wide(text);
        let bytes = wide.len() * 2;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes);
        if !hmem.is_null() {
            let ptr = GlobalLock(hmem) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
                GlobalUnlock(hmem);
                SetClipboardData(13 /* CF_UNICODETEXT */, hmem);
            }
        }
        CloseClipboard();
    }
}

unsafe fn create_ctrl(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
    font: HFONT,
) -> HWND {
    let cls = to_wide(class);
    let txt = to_wide(text);
    let tab_stop = if class == "BUTTON" && (style & BS_GROUPBOX as u32) == 0 {
        WS_TABSTOP
    } else {
        0
    };
    let hwnd = CreateWindowExW(
        0,
        cls.as_ptr(),
        txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | tab_stop | style,
        x,
        y,
        w,
        h,
        parent,
        id as isize as _,
        GetModuleHandleW(null()),
        null(),
    );
    SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
    hwnd
}

unsafe fn create_edit(
    parent: HWND,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: i32,
    font: HFONT,
) -> HWND {
    let cls = to_wide("EDIT");
    let txt = to_wide(text);
    let hwnd = CreateWindowExW(
        WS_EX_CLIENTEDGE,
        cls.as_ptr(),
        txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32 | style,
        x,
        y,
        w,
        h,
        parent,
        id as isize as _,
        GetModuleHandleW(null()),
        null(),
    );
    SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1);
    hwnd
}

impl AppStateWin {
    fn local_url(&self) -> String {
        format_http_url("127.0.0.1", self.current_port)
    }

    fn lan_url(&self) -> String {
        match &self.lan_ip {
            Some(ip) => format_http_url(ip, self.current_port),
            None => "Không có IP LAN".to_string(),
        }
    }

    fn refresh_state(&mut self) {
        self.last_refresh = Instant::now();
        let db = self.db.clone();
        let ctrl = self.server_ctrl.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            if let Ok(stats) = db.get_stats().await {
                let _ = tx.send(UiMsg::Stats(stats));
            }
            let st = ctrl.status().await;
            let _ = tx.send(UiMsg::ServerStatus(st));
        });
    }

    unsafe fn show_window(&self) {
        ShowWindow(self.hwnd, SW_RESTORE);
        ShowWindow(self.hwnd, SW_SHOW);
        SetForegroundWindow(self.hwnd);
    }

    unsafe fn apply_port(&mut self) {
        let port_str = get_text(self.h_edit_port);
        let Ok(new_port) = port_str.trim().parse::<u16>() else {
            set_text(self.h_label_msg, "Lỗi: Cổng (Port) không hợp lệ.");
            return;
        };
        if !is_valid_server_port(new_port) {
            set_text(
                self.h_label_msg,
                "Lỗi: Port phải nằm trong khoảng 1 - 65535 (ví dụ: 80, 3000, 8080).",
            );
            return;
        }
        let ctrl = self.server_ctrl.clone();
        let db = self.db.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match ctrl.start_on_port(new_port).await {
                Ok(_) => {
                    let _ = db.set_setting("server_port", &new_port.to_string()).await;
                    let _ = tx.send(UiMsg::PortApplied(new_port));
                    let _ = tx.send(UiMsg::ServerStatus(ServerStatus::Running(new_port)));
                    let _ = tx.send(UiMsg::StatusOk(format!(
                        "Đã chuyển sang cổng {} thành công!",
                        new_port
                    )));
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::StatusErr(e));
                }
            }
        });
    }

    fn backup_database(&self) {
        let db = self.db.clone();
        let rt = self.rt.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let default_name = format!(
                "knowledgehub_backup_{}.zip",
                chrono::Local::now().format("%Y%m%d_%H%M%S")
            );
            if let Some(dest) = rfd::FileDialog::new()
                .set_file_name(&default_name)
                .add_filter("KnowledgeHub Backup (ZIP)", &["zip"])
                .add_filter("SQLite Database (.db)", &["db"])
                .save_file()
            {
                rt.spawn(async move {
                    let is_zip = dest
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("zip"))
                        .unwrap_or(true);
                    let res = if is_zip {
                        db.backup_zip_to(&dest).await
                    } else {
                        db.backup_to(&dest).await
                    };
                    match res {
                        Ok(_) => {
                            let _ = tx.send(UiMsg::StatusOk(format!(
                                "Đã sao lưu: {}",
                                dest.display()
                            )));
                        }
                        Err(e) => {
                            let _ = tx.send(UiMsg::StatusErr(e));
                        }
                    }
                });
            }
        });
    }

    fn restore_database(&self) {
        let db = self.db.clone();
        let rt = self.rt.clone();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            if let Some(src) = rfd::FileDialog::new()
                .add_filter("Backup Files (ZIP / DB)", &["zip", "db"])
                .pick_file()
            {
                rt.spawn(async move {
                    match db.restore_any_from(&src).await {
                        Ok(_) => {
                            let _ = tx.send(UiMsg::StatusOk(
                                "Đã khôi phục dữ liệu thành công!".to_string(),
                            ));
                            if let Ok(stats) = db.get_stats().await {
                                let _ = tx.send(UiMsg::Stats(stats));
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(UiMsg::StatusErr(e));
                        }
                    }
                });
            }
        });
    }

    unsafe fn change_admin_password(&self) {
        let u = get_text(self.h_edit_user);
        let p = get_text(self.h_edit_pass);
        let c = get_text(self.h_edit_confirm);
        if p != c {
            set_text(self.h_label_msg, "Lỗi: Mật khẩu xác nhận không khớp.");
            return;
        }
        set_text(self.h_edit_pass, "");
        set_text(self.h_edit_confirm, "");
        let db = self.db.clone();
        let tx = self.tx.clone();
        self.rt.spawn(async move {
            match db.create_or_update_admin(&u, &p).await {
                Ok(_) => {
                    let _ = tx.send(UiMsg::StatusOk(format!(
                        "Đã cập nhật mật khẩu cho '{}'.",
                        u.trim()
                    )));
                    if let Ok(stats) = db.get_stats().await {
                        let _ = tx.send(UiMsg::Stats(stats));
                    }
                }
                Err(e) => {
                    let _ = tx.send(UiMsg::StatusErr(e));
                }
            }
        });
    }

    unsafe fn poll_events(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                UiMsg::Stats(s) => {
                    let size_str = if s.db_size_bytes >= 1024 * 1024 {
                        format!("{:.2} MB", s.db_size_bytes as f64 / (1024.0 * 1024.0))
                    } else {
                        format!("{:.1} KB", s.db_size_bytes as f64 / 1024.0)
                    };
                    set_text(
                        self.h_label_db_stats,
                        &format!(
                            "{}  •  {} danh mục  •  {} bài viết",
                            size_str, s.category_count, s.post_count
                        ),
                    );
                    if let Some(first) = s.admin_usernames.first() {
                        if get_text(self.h_edit_user).trim().is_empty() {
                            set_text(self.h_edit_user, first);
                        }
                    }
                }
                UiMsg::ServerStatus(st) => {
                    let txt = match st {
                        ServerStatus::Running(p) => {
                            if p != self.current_port {
                                self.current_port = p;
                                set_text(self.h_edit_port, &p.to_string());
                                set_text(self.h_edit_local, &self.local_url());
                                set_text(self.h_edit_lan, &self.lan_url());
                            }
                            "Đang chạy".to_string()
                        }
                        ServerStatus::Starting => "Đang khởi động...".to_string(),
                        ServerStatus::Error(e) => {
                            set_text(self.h_label_msg, &e);
                            "Lỗi khởi động".to_string()
                        }
                    };
                    set_text(self.h_status_server, &txt);
                }
                UiMsg::PortApplied(p) => {
                    self.current_port = p;
                    set_text(self.h_edit_port, &p.to_string());
                    set_text(self.h_edit_local, &self.local_url());
                    set_text(self.h_edit_lan, &self.lan_url());
                }
                UiMsg::StatusOk(m) | UiMsg::StatusErr(m) => {
                    set_text(self.h_label_msg, &m);
                }
            }
        }

        if self.last_refresh.elapsed() > Duration::from_secs(5) {
            self.refresh_state();
        }

        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.menu_open_id {
                self.show_window();
            } else if event.id == self.menu_web_id {
                let _ = open::that(self.local_url());
            } else if event.id == self.menu_quit_id {
                DestroyWindow(self.hwnd);
                PostQuitMessage(0);
            }
        }

        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                }
                | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                } => {
                    self.show_window();
                }
                _ => {}
            }
        }
    }
}

unsafe fn get_app(hwnd: HWND) -> Option<&'static mut AppStateWin> {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppStateWin;
    if ptr.is_null() {
        None
    } else {
        Some(&mut *ptr)
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CTLCOLORSTATIC => {
            let hdc = wparam as *mut core::ffi::c_void;
            SetBkMode(hdc, OPAQUE as i32);
            SetBkColor(hdc, GetSysColor(COLOR_BTNFACE));
            SetTextColor(hdc, GetSysColor(COLOR_WINDOWTEXT));
            GetSysColorBrush(COLOR_BTNFACE) as LRESULT
        }
        WM_TIMER => {
            if let Some(app) = get_app(hwnd) {
                app.poll_events();
            }
            0
        }
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as i32;
            let notify = ((wparam >> 16) & 0xFFFF) as u16;
            if notify == 0 {
                if let Some(app) = get_app(hwnd) {
                    match id {
                        ID_BTN_OPEN_WEB => {
                            let _ = open::that(app.local_url());
                        }
                        ID_BTN_COPY_LAN => {
                            let lan = app.lan_url();
                            copy_to_clipboard(hwnd, &lan);
                            set_text(app.h_label_msg, "Đã copy địa chỉ LAN vào clipboard!");
                        }
                        ID_BTN_APPLY_PORT => {
                            app.apply_port();
                        }
                        ID_CHK_AUTOSTART => {
                            let checked = SendMessageW(app.h_chk_autostart, BM_GETCHECK, 0, 0)
                                == BST_CHECKED_VAL as isize;
                            match autostart::set_autostart(checked) {
                                Ok(_) => {
                                    set_text(
                                        app.h_label_msg,
                                        if checked {
                                            "Đã bật tự khởi động cùng Windows."
                                        } else {
                                            "Đã tắt tự khởi động cùng Windows."
                                        },
                                    );
                                }
                                Err(e) => {
                                    SendMessageW(
                                        app.h_chk_autostart,
                                        BM_SETCHECK,
                                        if checked {
                                            BST_UNCHECKED_VAL
                                        } else {
                                            BST_CHECKED_VAL
                                        },
                                        0,
                                    );
                                    set_text(app.h_label_msg, &e);
                                }
                            }
                        }
                        ID_BTN_BACKUP => app.backup_database(),
                        ID_BTN_RESTORE => app.restore_database(),
                        ID_BTN_OPEN_DATA => {
                            if let Some(parent) = app.db.db_path.parent() {
                                let _ = open::that(PathBuf::from(parent));
                            }
                        }
                        ID_BTN_CHANGE_PASS => app.change_admin_password(),
                        ID_BTN_MINIMIZE => {
                            ShowWindow(hwnd, SW_HIDE);
                        }
                        ID_BTN_QUIT => {
                            DestroyWindow(hwnd);
                            PostQuitMessage(0);
                        }
                        _ => {}
                    }
                }
            }
            0
        }
        WM_CLOSE => {
            ShowWindow(hwnd, SW_HIDE);
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_ID);
            let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppStateWin;
            if !ptr.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let app = Box::from_raw(ptr);
                DeleteObject(app.h_font as _);
                if !app.h_icon_big.is_null() {
                    DestroyIcon(app.h_icon_big);
                }
                if !app.h_icon_small.is_null() {
                    DestroyIcon(app.h_icon_small);
                }
                drop(app);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn create_hicon_from_rgba(rgba: &[u8], w: u32, h: u32) -> HICON {
    let mut bgra = Vec::with_capacity(rgba.len());
    for chunk in rgba.chunks_exact(4) {
        bgra.push(chunk[2]);
        bgra.push(chunk[1]);
        bgra.push(chunk[0]);
        bgra.push(chunk[3]);
    }

    let hbm_color = CreateBitmap(w as i32, h as i32, 1, 32, bgra.as_ptr() as _);
    if hbm_color.is_null() {
        return null_mut();
    }

    let mask_row_bytes = ((w + 31) / 32 * 4) as usize;
    let mask = vec![0u8; mask_row_bytes * h as usize];
    let hbm_mask = CreateBitmap(w as i32, h as i32, 1, 1, mask.as_ptr() as _);
    if hbm_mask.is_null() {
        DeleteObject(hbm_color as _);
        return null_mut();
    }

    let info = ICONINFO {
        fIcon: 1,
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: hbm_mask,
        hbmColor: hbm_color,
    };
    let hicon = CreateIconIndirect(&info);
    DeleteObject(hbm_color as _);
    DeleteObject(hbm_mask as _);
    hicon
}

pub struct DesktopApp;

impl DesktopApp {
    pub fn run(
        db: DbManager,
        server_ctrl: ServerController,
        rt: Arc<tokio::runtime::Runtime>,
        port: u16,
        start_minimized: bool,
    ) -> Result<(), String> {
        unsafe {
            enable_visual_styles();
            let icc = INITCOMMONCONTROLSEX {
                dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
                dwICC: ICC_STANDARD_CLASSES,
            };
            InitCommonControlsEx(&icc);

            let hinstance: HINSTANCE = GetModuleHandleW(null());
            let class_name = to_wide("KnowledgeHubWin32Class");

            let (rgba_big, bw, bh) = generate_app_icon_rgba_sized(32);
            let h_icon_big = create_hicon_from_rgba(&rgba_big, bw, bh);
            let (rgba_small, sw, sh) = generate_app_icon_rgba_sized(16);
            let h_icon_small = create_hicon_from_rgba(&rgba_small, sw, sh);

            let fallback_icon = LoadIconW(null_mut(), IDI_APPLICATION);
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: if h_icon_big.is_null() {
                    fallback_icon
                } else {
                    h_icon_big
                },
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: if h_icon_small.is_null() {
                    h_icon_big
                } else {
                    h_icon_small
                },
            };
            RegisterClassExW(&wc);

            let title = to_wide(&format!(
                "KnowledgeHub v{} — Bảng điều khiển",
                env!("APP_BUILD_VERSION")
            ));
            let win_style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
            let ex_style = WS_EX_CONTROLPARENT;
            let client_w = 524;
            let client_h = 446;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: client_w,
                bottom: client_h,
            };
            AdjustWindowRectEx(&mut rc, win_style, 0, ex_style);
            let win_w = rc.right - rc.left;
            let win_h = rc.bottom - rc.top;
            let screen_w = GetSystemMetrics(SM_CXSCREEN);
            let screen_h = GetSystemMetrics(SM_CYSCREEN);
            let pos_x = ((screen_w - win_w) / 2).max(0);
            let pos_y = ((screen_h - win_h) / 2).max(0);

            let hwnd = CreateWindowExW(
                ex_style,
                class_name.as_ptr(),
                title.as_ptr(),
                win_style,
                pos_x,
                pos_y,
                win_w,
                win_h,
                null_mut(),
                null_mut(),
                hinstance,
                null(),
            );

            if !h_icon_big.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, h_icon_big as LPARAM);
            }
            if !h_icon_small.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, h_icon_small as LPARAM);
            }

            let font_name = to_wide("Segoe UI");
            let h_font = CreateFontW(
                -15,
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

            // Group 1: Web Server
            create_ctrl(
                hwnd,
                "BUTTON",
                "Máy chủ Web",
                BS_GROUPBOX as u32,
                14,
                12,
                496,
                144,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "STATIC",
                "Trạng thái:",
                SS_CENTERIMAGE as u32,
                28,
                36,
                70,
                22,
                0,
                h_font,
            );
            let h_status_server = create_ctrl(
                hwnd,
                "STATIC",
                "Đang khởi động...",
                SS_CENTERIMAGE as u32,
                102,
                36,
                178,
                22,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "STATIC",
                "Cổng:",
                SS_CENTERIMAGE as u32,
                288,
                36,
                38,
                22,
                0,
                h_font,
            );
            let h_edit_port = create_edit(
                hwnd,
                &port.to_string(),
                ES_NUMBER as u32,
                330,
                35,
                66,
                24,
                ID_EDIT_PORT,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Áp dụng",
                BS_PUSHBUTTON as u32,
                404,
                34,
                92,
                26,
                ID_BTN_APPLY_PORT,
                h_font,
            );

            create_ctrl(
                hwnd,
                "STATIC",
                "Local:",
                SS_CENTERIMAGE as u32,
                28,
                66,
                66,
                22,
                0,
                h_font,
            );
            let local_url = format_http_url("127.0.0.1", port);
            let h_edit_local = create_edit(
                hwnd,
                &local_url,
                ES_READONLY as u32,
                102,
                65,
                294,
                24,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Mở web",
                BS_PUSHBUTTON as u32,
                404,
                64,
                92,
                26,
                ID_BTN_OPEN_WEB,
                h_font,
            );

            let lan_ip = local_ip_address::local_ip().ok().map(|ip| ip.to_string());
            let lan_url = match &lan_ip {
                Some(ip) => format_http_url(ip, port),
                None => "Không có IP LAN".to_string(),
            };
            create_ctrl(
                hwnd,
                "STATIC",
                "LAN:",
                SS_CENTERIMAGE as u32,
                28,
                96,
                66,
                22,
                0,
                h_font,
            );
            let h_edit_lan = create_edit(
                hwnd,
                &lan_url,
                ES_READONLY as u32,
                102,
                95,
                294,
                24,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Sao chép",
                BS_PUSHBUTTON as u32,
                404,
                94,
                92,
                26,
                ID_BTN_COPY_LAN,
                h_font,
            );

            let h_chk_autostart = create_ctrl(
                hwnd,
                "BUTTON",
                "Tự khởi động cùng Windows",
                BS_AUTOCHECKBOX as u32,
                28,
                126,
                300,
                22,
                ID_CHK_AUTOSTART,
                h_font,
            );
            if autostart::is_autostart_enabled() {
                SendMessageW(h_chk_autostart, BM_SETCHECK, BST_CHECKED_VAL, 0);
            }

            // Group 2: Database Management
            create_ctrl(
                hwnd,
                "BUTTON",
                "Cơ sở dữ liệu",
                BS_GROUPBOX as u32,
                14,
                166,
                496,
                110,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "STATIC",
                "Dữ liệu:",
                SS_CENTERIMAGE as u32,
                28,
                190,
                66,
                22,
                0,
                h_font,
            );
            create_edit(
                hwnd,
                &db.db_path.display().to_string(),
                ES_READONLY as u32,
                102,
                189,
                394,
                24,
                0,
                h_font,
            );
            let h_label_db_stats = create_ctrl(
                hwnd,
                "STATIC",
                "Đang tải thống kê...",
                SS_CENTERIMAGE as u32,
                28,
                219,
                468,
                20,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Sao lưu (.zip)",
                BS_PUSHBUTTON as u32,
                28,
                244,
                150,
                26,
                ID_BTN_BACKUP,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Khôi phục",
                BS_PUSHBUTTON as u32,
                187,
                244,
                150,
                26,
                ID_BTN_RESTORE,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Mở thư mục",
                BS_PUSHBUTTON as u32,
                346,
                244,
                150,
                26,
                ID_BTN_OPEN_DATA,
                h_font,
            );

            // Group 3: Admin Password
            create_ctrl(
                hwnd,
                "BUTTON",
                "Tài khoản Admin",
                BS_GROUPBOX as u32,
                14,
                286,
                496,
                112,
                0,
                h_font,
            );
            create_ctrl(
                hwnd,
                "STATIC",
                "Tài khoản:",
                SS_CENTERIMAGE as u32,
                28,
                310,
                88,
                22,
                0,
                h_font,
            );
            let h_edit_user = create_edit(hwnd, "admin", 0, 120, 309, 190, 24, ID_EDIT_USER, h_font);

            create_ctrl(
                hwnd,
                "STATIC",
                "Mật khẩu mới:",
                SS_CENTERIMAGE as u32,
                28,
                338,
                88,
                22,
                0,
                h_font,
            );
            let h_edit_pass = create_edit(
                hwnd,
                "",
                ES_PASSWORD as u32,
                120,
                337,
                190,
                24,
                ID_EDIT_PASS,
                h_font,
            );

            create_ctrl(
                hwnd,
                "STATIC",
                "Xác nhận:",
                SS_CENTERIMAGE as u32,
                28,
                366,
                88,
                22,
                0,
                h_font,
            );
            let h_edit_confirm = create_edit(
                hwnd,
                "",
                ES_PASSWORD as u32,
                120,
                365,
                190,
                24,
                ID_EDIT_CONFIRM,
                h_font,
            );

            create_ctrl(
                hwnd,
                "BUTTON",
                "Đổi mật khẩu",
                BS_PUSHBUTTON as u32,
                326,
                336,
                170,
                26,
                ID_BTN_CHANGE_PASS,
                h_font,
            );

            // Bottom buttons & status
            create_ctrl(
                hwnd,
                "BUTTON",
                "Ẩn xuống khay",
                BS_PUSHBUTTON as u32,
                14,
                408,
                118,
                26,
                ID_BTN_MINIMIZE,
                h_font,
            );
            create_ctrl(
                hwnd,
                "BUTTON",
                "Thoát",
                BS_PUSHBUTTON as u32,
                140,
                408,
                84,
                26,
                ID_BTN_QUIT,
                h_font,
            );
            let h_label_msg = create_ctrl(
                hwnd,
                "STATIC",
                "Sẵn sàng.",
                (SS_CENTERIMAGE | SS_ENDELLIPSIS) as u32,
                236,
                408,
                274,
                26,
                0,
                h_font,
            );

            // System Tray
            let (rgba, w, h) = generate_app_icon_rgba();
            let tray_menu = Menu::new();
            let open_item = MenuItem::new("Mở bảng điều khiển", true, None);
            let web_item = MenuItem::new("Mở trang web", true, None);
            let quit_item = MenuItem::new("Thoát", true, None);
            let menu_open_id = open_item.id().clone();
            let menu_web_id = web_item.id().clone();
            let menu_quit_id = quit_item.id().clone();

            let _ = tray_menu.append(&open_item);
            let _ = tray_menu.append(&web_item);
            let _ = tray_menu.append(&PredefinedMenuItem::separator());
            let _ = tray_menu.append(&quit_item);

            let tray = tray_icon::Icon::from_rgba(rgba, w, h)
                .ok()
                .and_then(|icon| {
                    TrayIconBuilder::new()
                        .with_menu(Box::new(tray_menu))
                        .with_tooltip(&format!("KnowledgeHub v{}", env!("APP_BUILD_VERSION")))
                        .with_icon(icon)
                        .build()
                        .ok()
                });

            let (tx, rx) = mpsc::channel();
            let mut app = Box::new(AppStateWin {
                db,
                server_ctrl,
                rt,
                current_port: port,
                lan_ip,
                tx,
                rx,
                last_refresh: Instant::now() - Duration::from_secs(60),
                hwnd,
                h_status_server,
                h_edit_local,
                h_edit_lan,
                h_edit_port,
                h_chk_autostart,
                h_label_db_stats,
                h_edit_user,
                h_edit_pass,
                h_edit_confirm,
                h_label_msg,
                h_font,
                h_icon_big,
                h_icon_small,
                _tray: tray,
                menu_open_id,
                menu_web_id,
                menu_quit_id,
            });
            app.refresh_state();

            let raw_ptr = Box::into_raw(app);
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, raw_ptr as isize);

            SetTimer(hwnd, TIMER_ID, 200, None);

            if !start_minimized {
                ShowWindow(hwnd, SW_SHOW);
                UpdateWindow(hwnd);
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                if IsDialogMessageW(hwnd, &msg) == 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        Ok(())
    }
}
