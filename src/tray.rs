use crate::dac::store::MAX_PROFILES as MAX_DAC_PROFILES;
use crate::icon::{render_battery_icon, BatteryIcon};
use crate::monitor::picture::PROFILE_NAMES as MONITOR_PROFILE_NAMES;
use crate::mouse::profile::{report_rate_hz, LightforceMode, SurfaceMode, REPORT_RATES_HZ};
use crate::win32::{
    self, AppendMenuW, CreateBitmap, CreateDIBSection, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DeleteObject, DestroyIcon, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, GetDpiForWindow, GetMessageW, GetModuleHandleW,
    GetSystemMetricsForDpi, GetWindowLongPtrW, KillTimer, PostMessageW, PostQuitMessage,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    Shell_NotifyIconW, TrackPopupMenu, TranslateMessage, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DBT_DEVICEARRIVAL, DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED, DIB_RGB_COLORS, GUID, HICON,
    HWND, ICONINFO, LPARAM, LRESULT, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, MSG, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIN_BALLOONUSERCLICK, NOTIFYICONDATAW, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, POINT,
    RGBQUAD, SM_CXSMICON, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, UINT, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DEVICECHANGE,
    WM_DISPLAYCHANGE, WM_LBUTTONUP, WM_NULL, WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETTINGCHANGE,
    WM_TIMER, WNDCLASSEXW, WPARAM,
};
use parking_lot::Mutex;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

pub const TRAY_CLASS_NAME: &str = "LogiLiteTrayHiddenWnd";
pub const WM_TRAY_CALLBACK: UINT = WM_APP + 1;
pub const WM_LOGILITE_WAKE: UINT = WM_APP + 42;
pub const WM_LOGILITE_UPDATE: UINT = WM_APP + 43;
pub const WM_LOGILITE_QUIT: UINT = WM_APP + 44;
pub const WM_LOGILITE_HIDDEN: UINT = WM_APP + 45;

const HIDDEN_NOTICE_TITLE: &str = "LogiLite vẫn đang chạy";
const HIDDEN_NOTICE_TEXT: &str =
    "Cửa sổ đã ẩn. Bấm biểu tượng pin ở góc phải thanh taskbar, hoặc bấm vào đây, để mở lại.";

const TIMER_TOPOLOGY_RECONCILE: usize = 1;
const TIMER_RETRY_TRAY_ADD: usize = 2;
const TIMER_DISPLAY_RECONCILE: usize = 3;
const DISPLAY_SETTLE_MS: UINT = 2000;

const CMD_PROFILE_BASE: usize = 1001; // 1001..=1005
const CMD_KB_PROFILE_BASE: usize = 1100; // 1100..=1103
const CMD_MONITOR_PROFILE_BASE: usize = 1200;
const CMD_DAC_PROFILE_BASE: usize = 1300;
const CMD_RATE_BASE: usize = 2000; // 2000..=2006
const CMD_SURFACE_BASE: usize = 2500; // 2500=Auto, 2501=On, 2502=Off
const CMD_LIGHTFORCE_BASE: usize = 2510; // 2510=OpticalOnly, 2511=Hybrid
const CMD_OPEN_UI: usize = 3001;
const CMD_REFRESH: usize = 3002;
const CMD_TOGGLE_AUTOSTART: usize = 3003;
const CMD_QUIT: usize = 3004;

type IconKey = (BatteryIcon, i32);

const DEFAULT_DPI: UINT = 96;
const MIN_ICON_PX: i32 = 16;
const MAX_ICON_PX: i32 = 64;

#[derive(Debug, Clone)]
pub enum TrayAction {
    ShowWindow,
    SwitchProfile(u8),
    SwitchKeyboardProfile(u8),
    ApplyMonitorProfile(usize),
    ApplyDacProfile(usize),
    QuickSetPollingRate(u8),
    SetSurfaceMode(SurfaceMode),
    SetLightforceMode(LightforceMode),
    HardwareTopologyChanged,
    DisplayChanged,
    RefreshNow,
    ToggleAutostart(bool),
    Quit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayProfileItem {
    pub slot: u8,
    pub name: String,
    pub enabled: bool,
    pub dpi: u16,
    pub rate_hz: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayViewState {
    pub connected: bool,
    pub is_sleeping: bool,
    pub battery_pct: Option<u8>,
    pub charging: bool,
    pub charging_label: String,
    pub active_slot: u8,
    pub active_dpi: u16,
    pub active_rate_idx: u8,
    pub supported_rate_mask: u16,
    pub surface_mode: Option<SurfaceMode>,
    pub lightforce_mode: Option<LightforceMode>,
    pub profiles: Vec<TrayProfileItem>,
    pub kb_connected: bool,
    pub kb_active_profile: u8,
    pub kb_profile_count: u8,
    pub kb_profile_names: [String; 4],
    pub kb_rate_label: String,
    pub monitor_connected: bool,
    pub monitor_active_profile: usize,
    pub dac_connected: bool,
    pub dac_active_profile: usize,
    pub dac_profile_names: Vec<String>,
}

impl Default for TrayViewState {
    fn default() -> Self {
        Self {
            connected: false,
            is_sleeping: false,
            battery_pct: None,
            charging: false,
            charging_label: "Đang tìm chuột...".into(),
            active_slot: 1,
            active_dpi: 800,
            active_rate_idx: 3,
            supported_rate_mask: 0x007F,
            surface_mode: None,
            lightforce_mode: None,
            profiles: Vec::new(),
            kb_connected: false,
            kb_active_profile: 0,
            kb_profile_count: 2,
            kb_profile_names: [
                "Gaming FPS".into(),
                "Gõ văn bản".into(),
                "Profile 3".into(),
                "Profile 4".into(),
            ],
            kb_rate_label: "8000 Hz".into(),
            monitor_connected: false,
            monitor_active_profile: 0,
            dac_connected: false,
            dac_active_profile: 0,
            dac_profile_names: Vec::new(),
        }
    }
}

impl TrayViewState {
    pub fn battery_icon(&self) -> BatteryIcon {
        BatteryIcon::from_status(
            self.battery_pct,
            self.charging,
            self.is_sleeping,
            self.connected,
        )
    }
}

pub fn try_wake_existing_instance() -> bool {
    let cls = win32::to_wide_null(TRAY_CLASS_NAME);
    for attempt in 0..5 {
        let hwnd = unsafe { FindWindowW(cls.as_ptr(), std::ptr::null()) };
        if !hwnd.is_null() {
            unsafe {
                PostMessageW(hwnd, WM_LOGILITE_WAKE, 0, 0);
            }
            return true;
        }
        if attempt < 4 {
            thread::sleep(Duration::from_millis(40));
        }
    }
    false
}

pub struct TrayController {
    state: Arc<Mutex<TrayViewState>>,
    hwnd_atomic: Arc<AtomicIsize>,
    shutdown_requested: Arc<AtomicBool>,
    join_handle: Option<thread::JoinHandle<()>>,
}

impl TrayController {
    pub fn spawn<F>(initial_state: TrayViewState, on_action: F) -> Self
    where
        F: Fn(TrayAction) + Send + Sync + 'static,
    {
        let state = Arc::new(Mutex::new(initial_state));
        let hwnd_atomic = Arc::new(AtomicIsize::new(0));
        let shutdown_requested = Arc::new(AtomicBool::new(false));
        let state_bg = Arc::clone(&state);
        let hwnd_bg = Arc::clone(&hwnd_atomic);
        let shutdown_bg = Arc::clone(&shutdown_requested);
        let callback: Arc<dyn Fn(TrayAction) + Send + Sync> = Arc::new(on_action);

        let join_handle = thread::Builder::new()
            .name("logilite-tray".into())
            .spawn(move || tray_thread_main(state_bg, hwnd_bg, shutdown_bg, callback))
            .expect("spawn tray thread");

        Self {
            state,
            hwnd_atomic,
            shutdown_requested,
            join_handle: Some(join_handle),
        }
    }

    pub fn update(&self, new_state: TrayViewState) {
        *self.state.lock() = new_state;
        let raw = self.hwnd_atomic.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                PostMessageW(raw as HWND, WM_LOGILITE_UPDATE, 0, 0);
            }
        }
    }

    pub fn notify_hidden(&self) {
        let raw = self.hwnd_atomic.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                PostMessageW(raw as HWND, WM_LOGILITE_HIDDEN, 0, 0);
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.shutdown_requested.store(true, Ordering::Release);
        let raw = self.hwnd_atomic.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                PostMessageW(raw as HWND, WM_LOGILITE_QUIT, 0, 0);
            }
        }
        if let Some(h) = self.join_handle.take() {
            let _ = h.join();
        }
    }
}

struct TrayWindowCtx {
    state: Arc<Mutex<TrayViewState>>,
    on_action: Arc<dyn Fn(TrayAction) + Send + Sync>,
    current_hicon: HICON,
    icon_added: bool,
    last_icon_key: Option<IconKey>,
    last_tooltip: String,
    wm_taskbar_created: UINT,
}

fn tray_thread_main(
    state: Arc<Mutex<TrayViewState>>,
    hwnd_atomic: Arc<AtomicIsize>,
    shutdown_requested: Arc<AtomicBool>,
    on_action: Arc<dyn Fn(TrayAction) + Send + Sync>,
) {
    let h_instance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let class_name = win32::to_wide_null(TRAY_CLASS_NAME);
    let taskbar_msg_name = win32::to_wide_null("TaskbarCreated");
    let wm_taskbar_created = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };

    let wc = WNDCLASSEXW {
        cb_size: std::mem::size_of::<WNDCLASSEXW>() as UINT,
        style: 0,
        lpfn_wnd_proc: Some(tray_wnd_proc),
        cb_cls_extra: 0,
        cb_wnd_extra: 0,
        h_instance,
        h_icon: std::ptr::null_mut(),
        h_cursor: std::ptr::null_mut(),
        h_br_background: std::ptr::null_mut(),
        lpsz_menu_name: std::ptr::null(),
        lpsz_class_name: class_name.as_ptr(),
        h_icon_sm: std::ptr::null_mut(),
    };
    unsafe {
        RegisterClassExW(&wc);
    }

    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            class_name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            h_instance,
            std::ptr::null_mut(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let ctx = Box::new(TrayWindowCtx {
        state,
        on_action,
        current_hicon: std::ptr::null_mut(),
        icon_added: false,
        last_icon_key: None,
        last_tooltip: String::new(),
        wm_taskbar_created,
    });
    let ctx_ptr = Box::into_raw(ctx);
    unsafe {
        SetWindowLongPtrW(hwnd, win32::GWLP_USERDATA, ctx_ptr as isize);
    }

    hwnd_atomic.store(hwnd as isize, Ordering::Release);

    if shutdown_requested.load(Ordering::Acquire) {
        unsafe {
            DestroyWindow(hwnd);
        }
    } else {
        // Add initial tray icon
        unsafe {
            refresh_tray_icon(hwnd, &mut *ctx_ptr);
        }
    }

    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    hwnd_atomic.store(0, Ordering::Release);

    unsafe {
        let mut boxed = Box::from_raw(ctx_ptr);
        if !boxed.current_hicon.is_null() {
            DestroyIcon(boxed.current_hicon);
            boxed.current_hicon = std::ptr::null_mut();
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: UINT,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    let ctx_ptr = GetWindowLongPtrW(hwnd, win32::GWLP_USERDATA) as *mut TrayWindowCtx;

    // Explorer restart recovery: re-add tray icon automatically.
    if !ctx_ptr.is_null() {
        let wm_tb = (*ctx_ptr).wm_taskbar_created;
        if wm_tb != 0 && msg == wm_tb {
            (*ctx_ptr).icon_added = false;
            (*ctx_ptr).last_icon_key = None;
            (*ctx_ptr).last_tooltip.clear();
            refresh_tray_icon(hwnd, &mut *ctx_ptr);
            return 0;
        }
    }

    match msg {
        WM_LOGILITE_WAKE => {
            if !ctx_ptr.is_null() {
                ((*ctx_ptr).on_action)(TrayAction::ShowWindow);
            }
            0
        }
        WM_LOGILITE_UPDATE | WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            if msg == WM_DISPLAYCHANGE {
                SetTimer(
                    hwnd,
                    TIMER_DISPLAY_RECONCILE,
                    DISPLAY_SETTLE_MS,
                    std::ptr::null(),
                );
            }
            if !ctx_ptr.is_null() {
                refresh_tray_icon(hwnd, &mut *ctx_ptr);
            }
            0
        }
        WM_LOGILITE_HIDDEN => {
            if !ctx_ptr.is_null() && (*ctx_ptr).icon_added {
                show_hidden_notice(hwnd);
            }
            0
        }
        WM_CLOSE => {
            if !ctx_ptr.is_null() {
                ((*ctx_ptr).on_action)(TrayAction::Quit);
            }
            0
        }
        WM_LOGILITE_QUIT => {
            KillTimer(hwnd, TIMER_TOPOLOGY_RECONCILE);
            KillTimer(hwnd, TIMER_RETRY_TRAY_ADD);
            KillTimer(hwnd, TIMER_DISPLAY_RECONCILE);
            if !ctx_ptr.is_null() {
                remove_tray_icon(hwnd, &mut *ctx_ptr);
            }
            DestroyWindow(hwnd);
            0
        }
        WM_DEVICECHANGE => {
            if matches!(
                w_param,
                DBT_DEVNODES_CHANGED | DBT_DEVICEARRIVAL | DBT_DEVICEREMOVECOMPLETE
            ) {
                // Debounce rapid USB arrival/removal bursts (600 ms).
                SetTimer(hwnd, TIMER_TOPOLOGY_RECONCILE, 600, std::ptr::null());
            }
            1
        }
        WM_POWERBROADCAST => {
            if matches!(w_param, PBT_APMRESUMESUSPEND | PBT_APMRESUMEAUTOMATIC) {
                // Give USB hubs 1 second to finish re-enumerating after system resume.
                SetTimer(hwnd, TIMER_TOPOLOGY_RECONCILE, 1000, std::ptr::null());
            }
            1
        }
        WM_TIMER => {
            if w_param == TIMER_TOPOLOGY_RECONCILE {
                KillTimer(hwnd, TIMER_TOPOLOGY_RECONCILE);
                if !ctx_ptr.is_null() {
                    ((*ctx_ptr).on_action)(TrayAction::HardwareTopologyChanged);
                }
            } else if w_param == TIMER_DISPLAY_RECONCILE {
                KillTimer(hwnd, TIMER_DISPLAY_RECONCILE);
                if !ctx_ptr.is_null() {
                    ((*ctx_ptr).on_action)(TrayAction::DisplayChanged);
                }
            } else if w_param == TIMER_RETRY_TRAY_ADD {
                KillTimer(hwnd, TIMER_RETRY_TRAY_ADD);
                if !ctx_ptr.is_null() && !(*ctx_ptr).icon_added {
                    refresh_tray_icon(hwnd, &mut *ctx_ptr);
                }
            }
            0
        }
        WM_TRAY_CALLBACK => {
            let ev = (l_param & 0xFFFF) as UINT;
            if !ctx_ptr.is_null() {
                if ev == WM_LBUTTONUP || ev == NIN_BALLOONUSERCLICK {
                    ((*ctx_ptr).on_action)(TrayAction::ShowWindow);
                } else if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                    show_context_menu(hwnd, &*ctx_ptr);
                }
            }
            0
        }
        WM_DESTROY => {
            KillTimer(hwnd, TIMER_TOPOLOGY_RECONCILE);
            KillTimer(hwnd, TIMER_RETRY_TRAY_ADD);
            KillTimer(hwnd, TIMER_DISPLAY_RECONCILE);
            if !ctx_ptr.is_null() {
                remove_tray_icon(hwnd, &mut *ctx_ptr);
            }
            SetWindowLongPtrW(hwnd, win32::GWLP_USERDATA, 0);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

fn copy_wide(target: &mut [u16], text: &str) {
    let room = target.len().saturating_sub(1);
    let mut used = 0;
    for ch in text.chars() {
        let mut units = [0; 2];
        let encoded = ch.encode_utf16(&mut units);
        if used + encoded.len() > room {
            break;
        }
        target[used..used + encoded.len()].copy_from_slice(encoded);
        used += encoded.len();
    }
    target[used..].fill(0);
}

unsafe fn show_hidden_notice(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    nid.u_flags = NIF_INFO;
    copy_wide(&mut nid.sz_info_title, HIDDEN_NOTICE_TITLE);
    copy_wide(&mut nid.sz_info, HIDDEN_NOTICE_TEXT);
    Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND, ctx: &mut TrayWindowCtx) {
    if ctx.icon_added {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hwnd = hwnd;
        nid.u_id = 1;
        Shell_NotifyIconW(NIM_DELETE, &nid);
        ctx.icon_added = false;
    }
    if !ctx.current_hicon.is_null() {
        DestroyIcon(ctx.current_hicon);
        ctx.current_hicon = std::ptr::null_mut();
    }
    ctx.last_icon_key = None;
    ctx.last_tooltip.clear();
}

unsafe fn refresh_tray_icon(hwnd: HWND, ctx: &mut TrayWindowCtx) {
    let snap = ctx.state.lock().clone();
    let icon_size = taskbar_icon_size();
    let icon_key = (snap.battery_icon(), icon_size);
    let tip = format_tooltip(&snap);

    // Skip GDI bitmap allocation and Shell_NotifyIconW when neither icon nor tooltip changed.
    if ctx.icon_added && ctx.last_icon_key == Some(icon_key) && ctx.last_tooltip == tip {
        return;
    }

    let need_new_icon = ctx.current_hicon.is_null() || ctx.last_icon_key != Some(icon_key);
    let mut old_icon: HICON = std::ptr::null_mut();
    let active_icon = if need_new_icon {
        let rgba = render_battery_icon(icon_key.0, icon_size as usize);
        let created = create_hicon(&rgba, icon_size);
        if !created.is_null() {
            old_icon = ctx.current_hicon;
            ctx.current_hicon = created;
            created
        } else {
            ctx.current_hicon
        }
    } else {
        ctx.current_hicon
    };

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cb_size = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    nid.u_flags = if !ctx.icon_added {
        NIF_MESSAGE | NIF_ICON | NIF_TIP
    } else {
        let mut f = NIF_MESSAGE;
        if need_new_icon {
            f |= NIF_ICON;
        }
        if ctx.last_tooltip != tip {
            f |= NIF_TIP;
        }
        f
    };
    nid.u_callback_message = WM_TRAY_CALLBACK;
    nid.h_icon = active_icon;
    nid.guid_item = GUID::default();

    copy_wide(&mut nid.sz_tip, &tip);

    let cmd = if ctx.icon_added { NIM_MODIFY } else { NIM_ADD };
    if Shell_NotifyIconW(cmd, &nid) != 0 {
        ctx.icon_added = true;
        ctx.last_icon_key = Some(icon_key);
        ctx.last_tooltip = tip;
    } else if ctx.icon_added {
        // Explorer may have dropped the icon; try re-adding cleanly before scheduling retry.
        nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
            ctx.icon_added = true;
            ctx.last_icon_key = Some(icon_key);
            ctx.last_tooltip = tip;
        } else {
            ctx.icon_added = false;
            SetTimer(hwnd, TIMER_RETRY_TRAY_ADD, 2000, std::ptr::null());
        }
    } else {
        // Explorer taskbar may not be ready yet during Windows startup: retry in 2s.
        SetTimer(hwnd, TIMER_RETRY_TRAY_ADD, 2000, std::ptr::null());
    }

    if !old_icon.is_null() {
        DestroyIcon(old_icon);
    }
}

fn format_tooltip(snap: &TrayViewState) -> String {
    let mouse_str = if snap.is_sleeping && snap.battery_pct.is_none() {
        "Chuột đang ngủ".into()
    } else if !snap.connected && snap.battery_pct.is_none() {
        "Chưa kết nối chuột".into()
    } else {
        let bat = match snap.battery_pct {
            Some(p) if snap.is_sleeping => format!("{}% (Ngủ)", p),
            Some(p) => format!("{}% ({})", p, snap.charging_label),
            None => "Ngủ".into(),
        };
        format!(
            "Pin: {} | {} DPI | {} Hz",
            bat,
            snap.active_dpi,
            report_rate_hz(snap.active_rate_idx)
        )
    };
    let kb_str = if snap.kb_connected {
        format!(
            "Phím: {} · P{}",
            snap.kb_rate_label,
            snap.kb_active_profile + 1
        )
    } else {
        "Phím: Chưa kết nối".into()
    };
    format!("LogiLite\n{}\n{}", mouse_str, kb_str)
}

unsafe fn show_context_menu(hwnd: HWND, ctx: &TrayWindowCtx) {
    let snap = ctx.state.lock().clone();
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }

    let mouse_hdr = match snap.battery_pct {
        Some(p) if snap.is_sleeping => format!("Chuột: {}% (Đang ngủ)", p),
        Some(p) => format!("Chuột: {}% ({})", p, snap.charging_label),
        None if snap.is_sleeping => "Chuột: Đang ngủ".into(),
        None => "Chuột: Chưa kết nối".into(),
    };
    let kb_hdr = if snap.kb_connected {
        format!(
            "Phím: Mix 87-III · P{} ({})",
            snap.kb_active_profile + 1,
            snap.kb_rate_label
        )
    } else {
        "Phím: Chưa kết nối".into()
    };
    let m_w = win32::to_wide_null(&mouse_hdr);
    let k_w = win32::to_wide_null(&kb_hdr);
    AppendMenuW(hmenu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, m_w.as_ptr());
    AppendMenuW(hmenu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, k_w.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

    // Mouse profile submenu (manual switch)
    let mut has_mouse_prof = false;
    let mouse_sub = CreatePopupMenu();
    if !mouse_sub.is_null() {
        for p in &snap.profiles {
            if !p.enabled {
                continue;
            }
            has_mouse_prof = true;
            let lbl = format!("P{}: {} ({} DPI · {} Hz)", p.slot, p.name, p.dpi, p.rate_hz);
            let w = win32::to_wide_null(&lbl);
            let flags = if p.slot == snap.active_slot {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            };
            AppendMenuW(
                mouse_sub,
                flags,
                CMD_PROFILE_BASE + p.slot.saturating_sub(1) as usize,
                w.as_ptr(),
            );
        }
        if has_mouse_prof {
            let lbl = win32::to_wide_null("Profile Chuột");
            AppendMenuW(hmenu, MF_POPUP, mouse_sub as usize, lbl.as_ptr());
        } else {
            DestroyMenu(mouse_sub);
        }
    }

    // Keyboard profile submenu (manual switch)
    if snap.kb_connected {
        let kb_sub = CreatePopupMenu();
        if !kb_sub.is_null() {
            let count = snap.kb_profile_count.clamp(1, 4);
            for i in 0..count {
                let name = snap
                    .kb_profile_names
                    .get(i as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("Profile");
                let lbl = format!("P{}: {}", i + 1, name);
                let w = win32::to_wide_null(&lbl);
                let flags = if i == snap.kb_active_profile {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(kb_sub, flags, CMD_KB_PROFILE_BASE + i as usize, w.as_ptr());
            }
            let lbl = win32::to_wide_null("Profile Bàn phím (Mix 87)");
            AppendMenuW(hmenu, MF_POPUP, kb_sub as usize, lbl.as_ptr());
        }
    }

    if snap.monitor_connected {
        let monitor_sub = CreatePopupMenu();
        if !monitor_sub.is_null() {
            for (idx, name) in MONITOR_PROFILE_NAMES.iter().enumerate() {
                let w = win32::to_wide_null(name);
                let flags = if idx == snap.monitor_active_profile {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(
                    monitor_sub,
                    flags,
                    CMD_MONITOR_PROFILE_BASE + idx,
                    w.as_ptr(),
                );
            }
            let lbl = win32::to_wide_null("Profile Màn hình");
            AppendMenuW(hmenu, MF_POPUP, monitor_sub as usize, lbl.as_ptr());
        }
    }

    if snap.dac_connected {
        let dac_sub = CreatePopupMenu();
        if !dac_sub.is_null() {
            for (idx, name) in snap.dac_profile_names.iter().enumerate() {
                let w = win32::to_wide_null(&name.replace('&', "&&"));
                let flags = if idx == snap.dac_active_profile {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(dac_sub, flags, CMD_DAC_PROFILE_BASE + idx, w.as_ptr());
            }
            let lbl = win32::to_wide_null("EQ tai nghe");
            AppendMenuW(hmenu, MF_POPUP, dac_sub as usize, lbl.as_ptr());
        }
    }

    if snap.connected && (snap.supported_rate_mask & 0x7F) != 0 {
        let rate_sub = CreatePopupMenu();
        if !rate_sub.is_null() {
            for (idx, &hz) in REPORT_RATES_HZ.iter().enumerate() {
                if (snap.supported_rate_mask & (1 << idx)) == 0 {
                    continue;
                }
                let lbl = format!("{} Hz", hz);
                let w = win32::to_wide_null(&lbl);
                let flags = if idx as u8 == snap.active_rate_idx {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(rate_sub, flags, CMD_RATE_BASE + idx, w.as_ptr());
            }
            let sub_lbl = win32::to_wide_null("Polling Rate Chuột");
            AppendMenuW(hmenu, MF_POPUP, rate_sub as usize, sub_lbl.as_ptr());
        }
    }

    if let Some(active_surface) = snap.surface_mode {
        let surf_sub = CreatePopupMenu();
        if !surf_sub.is_null() {
            for (idx, mode) in [SurfaceMode::Auto, SurfaceMode::On, SurfaceMode::Off]
                .into_iter()
                .enumerate()
            {
                let w = win32::to_wide_null(mode.label());
                let flags = if mode == active_surface {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(surf_sub, flags, CMD_SURFACE_BASE + idx, w.as_ptr());
            }
            let sub_lbl = win32::to_wide_null("Chế độ bề mặt di chuột");
            AppendMenuW(hmenu, MF_POPUP, surf_sub as usize, sub_lbl.as_ptr());
        }
    }

    if let Some(active_lf) = snap.lightforce_mode {
        let lf_sub = CreatePopupMenu();
        if !lf_sub.is_null() {
            for (idx, mode) in [LightforceMode::OpticalOnly, LightforceMode::Hybrid]
                .into_iter()
                .enumerate()
            {
                let w = win32::to_wide_null(mode.label());
                let flags = if mode == active_lf {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(lf_sub, flags, CMD_LIGHTFORCE_BASE + idx, w.as_ptr());
            }
            let sub_lbl = win32::to_wide_null("Công tắc LIGHTFORCE");
            AppendMenuW(hmenu, MF_POPUP, lf_sub as usize, sub_lbl.as_ptr());
        }
    }

    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

    let open_w = win32::to_wide_null("Mở LogiLite");
    AppendMenuW(hmenu, MF_STRING, CMD_OPEN_UI, open_w.as_ptr());

    let refresh_w = win32::to_wide_null("Đồng bộ thiết bị ngay");
    AppendMenuW(hmenu, MF_STRING, CMD_REFRESH, refresh_w.as_ptr());

    let autostart = win32::is_autostart_enabled();
    let auto_w = win32::to_wide_null("Khởi động cùng Windows (chạy ngầm)");
    AppendMenuW(
        hmenu,
        if autostart {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        },
        CMD_TOGGLE_AUTOSTART,
        auto_w.as_ptr(),
    );

    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
    let quit_w = win32::to_wide_null("Thoát hoàn toàn");
    AppendMenuW(hmenu, MF_STRING, CMD_QUIT, quit_w.as_ptr());

    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);

    let cmd = TrackPopupMenu(
        hmenu,
        TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
        pt.x,
        pt.y,
        0,
        hwnd,
        std::ptr::null(),
    ) as usize;

    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(hmenu);

    if (CMD_PROFILE_BASE..CMD_PROFILE_BASE + 5).contains(&cmd) {
        let slot = (cmd - CMD_PROFILE_BASE + 1) as u8;
        (ctx.on_action)(TrayAction::SwitchProfile(slot));
    } else if (CMD_KB_PROFILE_BASE..CMD_KB_PROFILE_BASE + 4).contains(&cmd) {
        let idx = (cmd - CMD_KB_PROFILE_BASE) as u8;
        (ctx.on_action)(TrayAction::SwitchKeyboardProfile(idx));
    } else if (CMD_MONITOR_PROFILE_BASE..CMD_MONITOR_PROFILE_BASE + MONITOR_PROFILE_NAMES.len())
        .contains(&cmd)
    {
        (ctx.on_action)(TrayAction::ApplyMonitorProfile(
            cmd - CMD_MONITOR_PROFILE_BASE,
        ));
    } else if (CMD_DAC_PROFILE_BASE..CMD_DAC_PROFILE_BASE + MAX_DAC_PROFILES).contains(&cmd) {
        (ctx.on_action)(TrayAction::ApplyDacProfile(cmd - CMD_DAC_PROFILE_BASE));
    } else if (CMD_RATE_BASE..CMD_RATE_BASE + 7).contains(&cmd) {
        let rate_idx = (cmd - CMD_RATE_BASE) as u8;
        (ctx.on_action)(TrayAction::QuickSetPollingRate(rate_idx));
    } else if (CMD_SURFACE_BASE..CMD_SURFACE_BASE + 3).contains(&cmd) {
        let mode = match cmd - CMD_SURFACE_BASE {
            0 => SurfaceMode::Auto,
            1 => SurfaceMode::On,
            _ => SurfaceMode::Off,
        };
        (ctx.on_action)(TrayAction::SetSurfaceMode(mode));
    } else if (CMD_LIGHTFORCE_BASE..CMD_LIGHTFORCE_BASE + 2).contains(&cmd) {
        let mode = match cmd - CMD_LIGHTFORCE_BASE {
            0 => LightforceMode::OpticalOnly,
            _ => LightforceMode::Hybrid,
        };
        (ctx.on_action)(TrayAction::SetLightforceMode(mode));
    } else if cmd == CMD_OPEN_UI {
        (ctx.on_action)(TrayAction::ShowWindow);
    } else if cmd == CMD_REFRESH {
        (ctx.on_action)(TrayAction::RefreshNow);
    } else if cmd == CMD_TOGGLE_AUTOSTART {
        (ctx.on_action)(TrayAction::ToggleAutostart(!autostart));
    } else if cmd == CMD_QUIT {
        (ctx.on_action)(TrayAction::Quit);
    }
}

unsafe fn taskbar_icon_size() -> i32 {
    let class_name = win32::to_wide_null("Shell_TrayWnd");
    let taskbar = FindWindowW(class_name.as_ptr(), std::ptr::null());
    let dpi = if taskbar.is_null() {
        0
    } else {
        GetDpiForWindow(taskbar)
    };
    let dpi = if dpi == 0 { DEFAULT_DPI } else { dpi };
    GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(MIN_ICON_PX, MAX_ICON_PX)
}

unsafe fn create_hicon(rgba: &[u8], size: i32) -> HICON {
    let bmi = BITMAPINFO {
        bmi_header: BITMAPINFOHEADER {
            bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            bi_width: size,
            bi_height: -size,
            bi_planes: 1,
            bi_bit_count: 32,
            bi_compression: BI_RGB,
            bi_size_image: 0,
            bi_x_pels_per_meter: 0,
            bi_y_pels_per_meter: 0,
            bi_clr_used: 0,
            bi_clr_important: 0,
        },
        bmi_colors: [RGBQUAD {
            rgb_blue: 0,
            rgb_green: 0,
            rgb_red: 0,
            rgb_reserved: 0,
        }],
    };
    let mut bits_ptr: *mut c_void = std::ptr::null_mut();
    let hbm_color = CreateDIBSection(
        std::ptr::null_mut(),
        &bmi,
        DIB_RGB_COLORS,
        &mut bits_ptr,
        std::ptr::null_mut(),
        0,
    );
    if hbm_color.is_null() || bits_ptr.is_null() {
        if !hbm_color.is_null() {
            DeleteObject(hbm_color);
        }
        return std::ptr::null_mut();
    }
    let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, rgba.len());
    for (out, px) in dst
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(rgba.as_chunks::<4>().0.iter())
    {
        out.copy_from_slice(&[px[2], px[1], px[0], px[3]]);
    }

    let mask_stride = (size as usize).div_ceil(16) * 2;
    let mask_bytes = vec![0u8; mask_stride * size as usize];
    let hbm_mask = CreateBitmap(size, size, 1, 1, mask_bytes.as_ptr() as *const c_void);
    if hbm_mask.is_null() {
        DeleteObject(hbm_color);
        return std::ptr::null_mut();
    }

    let info = ICONINFO {
        f_icon: 1,
        x_hotspot: 0,
        y_hotspot: 0,
        hbm_mask,
        hbm_color,
    };
    let hicon = CreateIconIndirect(&info);

    DeleteObject(hbm_color);
    DeleteObject(hbm_mask);
    hicon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_copy_wide_keeps_terminator_and_whole_characters() {
        let mut target = [0xFFFF; 4];
        copy_wide(&mut target, "ab🎮");
        assert_eq!(target, [u16::from(b'a'), u16::from(b'b'), 0, 0]);
        copy_wide(&mut target, "abcdef");
        assert_eq!(target[3], 0);
        copy_wide(&mut target, "");
        assert_eq!(target, [0; 4]);
    }

    #[test]
    fn test_hidden_notice_fits_the_windows_limits() {
        assert!(HIDDEN_NOTICE_TITLE.encode_utf16().count() < 64);
        assert!(HIDDEN_NOTICE_TEXT.encode_utf16().count() < 256);
    }

    #[test]
    fn test_create_hicon_at_every_taskbar_size() {
        for size in [16, 20, 24, 28, 32, 40, 48] {
            let rgba = render_battery_icon(BatteryIcon::Level(84), size as usize);
            unsafe {
                let icon = create_hicon(&rgba, size);
                assert!(!icon.is_null());
                assert_ne!(DestroyIcon(icon), 0);
            }
        }
        assert!((MIN_ICON_PX..=MAX_ICON_PX).contains(&unsafe { taskbar_icon_size() }));
    }

    #[test]
    fn test_tray_state_icon_key_and_tooltip() {
        let mut s = TrayViewState::default();
        assert_eq!(s.battery_icon(), BatteryIcon::Idle(None));
        assert!(format_tooltip(&s).contains("Chưa kết nối"));

        let sleep_cold = TrayViewState {
            is_sleeping: true,
            ..Default::default()
        };
        assert!(format_tooltip(&sleep_cold).contains("đang ngủ"));

        s.connected = true;
        s.battery_pct = Some(84);
        s.charging = true;
        s.charging_label = "Đang sạc".into();
        s.active_dpi = 800;
        s.active_rate_idx = 5;
        s.active_slot = 1;
        assert_eq!(s.battery_icon(), BatteryIcon::Charging(Some(84)));
        let tip = format_tooltip(&s);
        assert!(tip.contains("84% (Đang sạc)"));
        assert!(tip.contains("4000 Hz"));

        let def_vi = TrayViewState::default();
        assert_eq!(def_vi.charging_label, "Đang tìm chuột...");
        assert_eq!(def_vi.clone(), def_vi);
    }
}
