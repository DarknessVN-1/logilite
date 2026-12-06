use crate::config::Language;
use crate::profile::{report_rate_hz, LightforceMode, SurfaceMode, REPORT_RATES_HZ};
use crate::win32::{
    self, AppendMenuW, CreateBitmap, CreateDIBSection, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DeleteObject, DestroyIcon, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetCursorPos, GetMessageW, GetModuleHandleW, GetWindowLongPtrW,
    KillTimer, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, Shell_NotifyIconW, TrackPopupMenu,
    TranslateMessage, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DBT_DEVICEARRIVAL,
    DBT_DEVICEREMOVECOMPLETE, DBT_DEVNODES_CHANGED, DIB_RGB_COLORS, GUID, HICON, HWND, ICONINFO,
    LPARAM, LRESULT, MF_CHECKED, MF_DISABLED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG,
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, POINT, RGBQUAD, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, UINT, WM_APP, WM_CLOSE, WM_CONTEXTMENU,
    WM_DESTROY, WM_DEVICECHANGE, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_POWERBROADCAST,
    WM_RBUTTONUP, WM_TIMER, WNDCLASSEXW, WPARAM,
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

const TIMER_TOPOLOGY_RECONCILE: usize = 1;
const TIMER_RETRY_TRAY_ADD: usize = 2;

const CMD_PROFILE_BASE: usize = 1001; // 1001..=1005
const CMD_RATE_BASE: usize = 2000; // 2000..=2006
const CMD_SURFACE_BASE: usize = 2500; // 2500=Auto, 2501=On, 2502=Off
const CMD_LIGHTFORCE_BASE: usize = 2510; // 2510=OpticalOnly, 2511=Hybrid
const CMD_OPEN_UI: usize = 3001;
const CMD_REFRESH: usize = 3002;
const CMD_TOGGLE_AUTOSTART: usize = 3003;
const CMD_QUIT: usize = 3004;
const CMD_LANG_VI: usize = 3010;
const CMD_LANG_EN: usize = 3011;

pub type IconKey = (Option<u8>, bool, bool, bool);

#[derive(Debug, Clone)]
pub enum TrayAction {
    ShowWindow,
    SwitchProfile(u8),
    QuickSetPollingRate(u8),
    SetSurfaceMode(SurfaceMode),
    SetLightforceMode(LightforceMode),
    SetLanguage(Language),
    HardwareTopologyChanged,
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
    pub language: Language,
    pub model_name: String,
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
}

impl TrayViewState {
    pub fn default_for_lang(lang: Language) -> Self {
        Self {
            language: lang,
            model_name: "LogiLite".into(),
            connected: false,
            is_sleeping: false,
            battery_pct: None,
            charging: false,
            charging_label: lang
                .pick("Đang tìm chuột...", "Searching for mouse...")
                .into(),
            active_slot: 1,
            active_dpi: 800,
            active_rate_idx: 3,
            supported_rate_mask: 0x007F,
            surface_mode: None,
            lightforce_mode: None,
            profiles: Vec::new(),
        }
    }

    pub fn icon_key(&self) -> IconKey {
        (
            self.battery_pct,
            self.charging,
            self.is_sleeping,
            self.connected,
        )
    }
}

impl Default for TrayViewState {
    fn default() -> Self {
        Self::default_for_lang(Language::Vi)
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

    // Cleanup Box<TrayWindowCtx>
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, win32::GWLP_USERDATA) as *mut TrayWindowCtx;
        if !ptr.is_null() {
            SetWindowLongPtrW(hwnd, win32::GWLP_USERDATA, 0);
            let mut boxed = Box::from_raw(ptr);
            if !boxed.current_hicon.is_null() {
                DestroyIcon(boxed.current_hicon);
                boxed.current_hicon = std::ptr::null_mut();
            }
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
        WM_LOGILITE_UPDATE => {
            if !ctx_ptr.is_null() {
                refresh_tray_icon(hwnd, &mut *ctx_ptr);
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
                if ev == WM_LBUTTONUP || ev == WM_LBUTTONDBLCLK {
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
            if !ctx_ptr.is_null() {
                remove_tray_icon(hwnd, &mut *ctx_ptr);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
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
    let icon_key = snap.icon_key();
    let tip = format_tooltip(&snap);

    // Skip GDI bitmap allocation and Shell_NotifyIconW when neither icon nor tooltip changed.
    if ctx.icon_added && ctx.last_icon_key == Some(icon_key) && ctx.last_tooltip == tip {
        return;
    }

    let need_new_icon = ctx.current_hicon.is_null() || ctx.last_icon_key != Some(icon_key);
    let mut old_icon: HICON = std::ptr::null_mut();
    let active_icon = if need_new_icon {
        let rgba = render_battery_icon_rgba(
            snap.battery_pct,
            snap.charging,
            snap.is_sleeping,
            snap.connected,
        );
        let created = create_hicon_from_rgba32(&rgba);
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

    let wide_tip: Vec<u16> = tip.encode_utf16().take(127).collect();
    for (i, &c) in wide_tip.iter().enumerate() {
        nid.sz_tip[i] = c;
    }
    nid.sz_tip[wide_tip.len()] = 0;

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
    let lang = snap.language;
    if snap.is_sleeping && snap.battery_pct.is_none() {
        return lang
            .pick(
                "LogiLite — Chuột đang ngủ (di chuyển chuột để kết nối)",
                "LogiLite — Mouse sleeping (move mouse to connect)",
            )
            .into();
    }
    if !snap.connected && snap.battery_pct.is_none() {
        return lang
            .pick(
                "LogiLite — Chưa kết nối chuột Logitech",
                "LogiLite — No Logitech mouse connected",
            )
            .into();
    }
    let bat_str = match snap.battery_pct {
        Some(p) if snap.is_sleeping => match lang {
            Language::Vi => format!("{}% (Đang ngủ)", p),
            Language::En => format!("{}% (Sleeping)", p),
        },
        Some(p) => format!("{}% ({})", p, snap.charging_label),
        None => lang.pick("Đang ngủ", "Sleeping").into(),
    };
    match lang {
        Language::Vi => format!(
            "LogiLite — {}\nPin: {} | {} DPI | {} Hz | C{}",
            snap.model_name,
            bat_str,
            snap.active_dpi,
            report_rate_hz(snap.active_rate_idx),
            snap.active_slot
        ),
        Language::En => format!(
            "LogiLite — {}\nBattery: {} | {} DPI | {} Hz | P{}",
            snap.model_name,
            bat_str,
            snap.active_dpi,
            report_rate_hz(snap.active_rate_idx),
            snap.active_slot
        ),
    }
}

unsafe fn show_context_menu(hwnd: HWND, ctx: &TrayWindowCtx) {
    let snap = ctx.state.lock().clone();
    let lang = snap.language;
    let hmenu = CreatePopupMenu();
    if hmenu.is_null() {
        return;
    }

    // Header status line
    let header_text = match snap.battery_pct {
        Some(p) if snap.is_sleeping => match lang {
            Language::Vi => format!("{} • Pin: {}% (Đang ngủ)", snap.model_name, p),
            Language::En => format!("{} • Battery: {}% (Sleeping)", snap.model_name, p),
        },
        Some(p) => match lang {
            Language::Vi => format!(
                "{} • Pin: {}% ({})",
                snap.model_name, p, snap.charging_label
            ),
            Language::En => {
                format!(
                    "{} • Battery: {}% ({})",
                    snap.model_name, p, snap.charging_label
                )
            }
        },
        None if snap.is_sleeping => match lang {
            Language::Vi => format!("{} • Đang ngủ", snap.model_name),
            Language::En => format!("{} • Sleeping", snap.model_name),
        },
        None => match lang {
            Language::Vi => format!("{} • Chưa kết nối", snap.model_name),
            Language::En => format!("{} • Disconnected", snap.model_name),
        },
    };
    let h_w = win32::to_wide_null(&header_text);
    AppendMenuW(hmenu, MF_STRING | MF_DISABLED | MF_GRAYED, 0, h_w.as_ptr());
    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

    // Enabled Profile slots
    let mut added_prof = false;
    for p in &snap.profiles {
        if !p.enabled {
            continue;
        }
        added_prof = true;
        let label = match lang {
            Language::Vi => format!(
                "Cấu hình {}: {}  ({} DPI • {} Hz)",
                p.slot, p.name, p.dpi, p.rate_hz
            ),
            Language::En => format!(
                "Profile {}: {}  ({} DPI • {} Hz)",
                p.slot, p.name, p.dpi, p.rate_hz
            ),
        };
        let w = win32::to_wide_null(&label);
        let flags = if p.slot == snap.active_slot {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING
        };
        AppendMenuW(
            hmenu,
            flags,
            CMD_PROFILE_BASE + p.slot.saturating_sub(1) as usize,
            w.as_ptr(),
        );
    }
    if added_prof {
        AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());
    }

    // Quick Report Rate submenu (only when connected with supported rates)
    if snap.connected && snap.supported_rate_mask != 0 {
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
            let sub_lbl = win32::to_wide_null(lang.pick("Tần số gửi tín hiệu", "Polling Rate"));
            AppendMenuW(hmenu, MF_POPUP, rate_sub as usize, sub_lbl.as_ptr());
        }
    }

    // Gaming Surface Mode submenu (only when supported by hardware)
    if let Some(active_surface) = snap.surface_mode {
        let surf_sub = CreatePopupMenu();
        if !surf_sub.is_null() {
            for (idx, mode) in [SurfaceMode::Auto, SurfaceMode::On, SurfaceMode::Off]
                .into_iter()
                .enumerate()
            {
                let w = win32::to_wide_null(mode.label(lang));
                let flags = if mode == active_surface {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(surf_sub, flags, CMD_SURFACE_BASE + idx, w.as_ptr());
            }
            let sub_lbl =
                win32::to_wide_null(lang.pick("Chế độ bề mặt di chuột", "Gaming Surface Mode"));
            AppendMenuW(hmenu, MF_POPUP, surf_sub as usize, sub_lbl.as_ptr());
        }
    }

    // LIGHTFORCE Switch Mode submenu (only when supported by hardware)
    if let Some(active_lf) = snap.lightforce_mode {
        let lf_sub = CreatePopupMenu();
        if !lf_sub.is_null() {
            for (idx, mode) in [LightforceMode::OpticalOnly, LightforceMode::Hybrid]
                .into_iter()
                .enumerate()
            {
                let w = win32::to_wide_null(mode.label(lang));
                let flags = if mode == active_lf {
                    MF_STRING | MF_CHECKED
                } else {
                    MF_STRING
                };
                AppendMenuW(lf_sub, flags, CMD_LIGHTFORCE_BASE + idx, w.as_ptr());
            }
            let sub_lbl =
                win32::to_wide_null(lang.pick("Công tắc LIGHTFORCE", "LIGHTFORCE Switches"));
            AppendMenuW(hmenu, MF_POPUP, lf_sub as usize, sub_lbl.as_ptr());
        }
    }

    // Language submenu
    let lang_sub = CreatePopupMenu();
    if !lang_sub.is_null() {
        let vi_w = win32::to_wide_null("Tiếng Việt");
        let en_w = win32::to_wide_null("English");
        AppendMenuW(
            lang_sub,
            if lang == Language::Vi {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
            CMD_LANG_VI,
            vi_w.as_ptr(),
        );
        AppendMenuW(
            lang_sub,
            if lang == Language::En {
                MF_STRING | MF_CHECKED
            } else {
                MF_STRING
            },
            CMD_LANG_EN,
            en_w.as_ptr(),
        );
        let sub_lbl = win32::to_wide_null(lang.pick("Ngôn ngữ (Language)", "Language"));
        AppendMenuW(hmenu, MF_POPUP, lang_sub as usize, sub_lbl.as_ptr());
    }

    AppendMenuW(hmenu, MF_SEPARATOR, 0, std::ptr::null());

    let open_w = win32::to_wide_null(lang.pick("Mở LogiLite", "Open LogiLite"));
    AppendMenuW(hmenu, MF_STRING, CMD_OPEN_UI, open_w.as_ptr());

    let refresh_w = win32::to_wide_null(lang.pick("Cập nhật pin ngay", "Refresh Battery Now"));
    AppendMenuW(hmenu, MF_STRING, CMD_REFRESH, refresh_w.as_ptr());

    let autostart = win32::is_autostart_enabled();
    let auto_w = win32::to_wide_null(lang.pick(
        "Khởi động cùng Windows (chạy ngầm)",
        "Start with Windows (Tray)",
    ));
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
    let quit_w = win32::to_wide_null(lang.pick("Thoát hoàn toàn", "Quit LogiLite"));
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

    // MSDN Q135788: post a benign WM_NULL so subsequent context menus dismiss reliably on click-away.
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(hmenu);

    if (CMD_PROFILE_BASE..CMD_PROFILE_BASE + 5).contains(&cmd) {
        let slot = (cmd - CMD_PROFILE_BASE + 1) as u8;
        (ctx.on_action)(TrayAction::SwitchProfile(slot));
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
    } else if cmd == CMD_LANG_VI {
        (ctx.on_action)(TrayAction::SetLanguage(Language::Vi));
    } else if cmd == CMD_LANG_EN {
        (ctx.on_action)(TrayAction::SetLanguage(Language::En));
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

unsafe fn create_hicon_from_rgba32(rgba: &[u8; 32 * 32 * 4]) -> HICON {
    let bmi = BITMAPINFO {
        bmi_header: BITMAPINFOHEADER {
            bi_size: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            bi_width: 32,
            bi_height: -32, // Top-down DIB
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
    let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, 32 * 32 * 4);
    for i in 0..(32 * 32) {
        let r = rgba[i * 4];
        let g = rgba[i * 4 + 1];
        let b = rgba[i * 4 + 2];
        let a = rgba[i * 4 + 3];
        dst[i * 4] = b;
        dst[i * 4 + 1] = g;
        dst[i * 4 + 2] = r;
        dst[i * 4 + 3] = a;
    }

    let mask_bytes = [0u8; 32 * 4];
    let hbm_mask = CreateBitmap(32, 32, 1, 1, mask_bytes.as_ptr() as *const c_void);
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

/// Renders a crisp 32x32 RGBA system tray icon showing live battery percentage digits
/// and a color-coded bottom health bar.
pub fn render_battery_icon_rgba(
    battery_pct: Option<u8>,
    charging: bool,
    is_sleeping: bool,
    connected: bool,
) -> [u8; 32 * 32 * 4] {
    let mut buf = [0u8; 32 * 32 * 4];

    let set_px = |b: &mut [u8; 32 * 32 * 4], x: i32, y: i32, rgba: [u8; 4]| {
        if (0..32).contains(&x) && (0..32).contains(&y) {
            let idx = ((y as usize) * 32 + (x as usize)) * 4;
            b[idx..idx + 4].copy_from_slice(&rgba);
        }
    };

    let accent: [u8; 4] = if charging {
        [0x3B, 0x82, 0xF6, 0xFF] // Obsidian Blue charging
    } else if !connected && battery_pct.is_none() {
        [0x52, 0x52, 0x5E, 0xFF] // Muted offline
    } else {
        match battery_pct {
            Some(p) if p >= 50 => [0x22, 0xC5, 0x5E, 0xFF], // Green
            Some(p) if p >= 20 => [0xF5, 0x9E, 0x0B, 0xFF], // Amber
            Some(_) => [0xEF, 0x44, 0x44, 0xFF],            // Red
            None => [0x52, 0x52, 0x5E, 0xFF],
        }
    };

    let bg = [0x11, 0x11, 0x14, 0xFF];
    let border = if charging {
        [0x3B, 0x82, 0xF6, 0xFF]
    } else {
        [0x24, 0x24, 0x2B, 0xFF]
    };

    // Rounded badge 32x32 (cut 2px corners)
    for y in 0..32i32 {
        for x in 0..32i32 {
            let dx = x.min(31 - x);
            let dy = y.min(31 - y);
            if dx + dy < 3 {
                continue;
            }
            let is_border = x == 0 || x == 31 || y == 0 || y == 31 || (dx + dy == 3);
            set_px(&mut buf, x, y, if is_border { border } else { bg });
        }
    }

    // Bottom health progress bar (y = 25..30, x = 3..29 -> width 26px)
    let fill_w = match battery_pct {
        Some(p) => (((p.min(100) as u32) * 26 + 50) / 100).max(2) as i32,
        None => 0,
    };
    let track = [0x18, 0x18, 0x1D, 0xFF];
    for y in 25..30i32 {
        for x in 3..29i32 {
            let c = if (x - 3) < fill_w { accent } else { track };
            set_px(&mut buf, x, y, c);
        }
    }

    // Text color (slightly dimmed if sleeping)
    let fg: [u8; 4] = if is_sleeping {
        [0x8E, 0x8E, 0x98, 0xFF]
    } else if charging {
        [0xDB, 0xEA, 0xFE, 0xFF]
    } else {
        [0xF4, 0xF4, 0xF6, 0xFF]
    };

    // Draw bold digits in upper area (y = 5..21)
    let text = match battery_pct {
        Some(p) => format!("{}", p.min(100)),
        None if is_sleeping => "ZZ".to_string(),
        None => "--".to_string(),
    };

    if text == "100" {
        // Symmetric 3px outer margins + 2px inter-digit gaps: '1'(3..11) '0'(11..19) '0'(21..29)
        draw_glyph_scaled(&mut buf, '1', (3, 6), (2, 2), fg, true);
        draw_glyph_scaled(&mut buf, '0', (11, 6), (2, 2), fg, true);
        draw_glyph_scaled(&mut buf, '0', (21, 6), (2, 2), fg, true);
    } else {
        let chars: Vec<char> = text.chars().collect();
        let gw = 5 * 2; // 10px per glyph
        let gap = 2;
        let total_w = (chars.len() as i32) * gw + ((chars.len().saturating_sub(1)) as i32) * gap;
        let mut cx = (32 - total_w) / 2;
        for ch in chars {
            draw_glyph_scaled(&mut buf, ch, (cx, 6), (2, 2), fg, false);
            cx += gw + gap;
        }
    }

    buf
}

fn glyph_5x7(ch: char) -> [u8; 7] {
    match ch {
        '0' => [
            0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110,
        ],
        '1' => [
            0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110,
        ],
        '2' => [
            0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
        ],
        '3' => [
            0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110,
        ],
        '4' => [
            0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010,
        ],
        '5' => [
            0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110,
        ],
        '6' => [
            0b01110, 0b10000, 0b11110, 0b10001, 0b10001, 0b10001, 0b01110,
        ],
        '7' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000,
        ],
        '8' => [
            0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110,
        ],
        '9' => [
            0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100,
        ],
        'Z' => [
            0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111,
        ],
        '-' => [
            0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000,
        ],
        _ => [0; 7],
    }
}

fn glyph_4x7_narrow(ch: char) -> [u8; 7] {
    match ch {
        '1' => [0b0100, 0b1100, 0b0100, 0b0100, 0b0100, 0b0100, 0b1110],
        '0' => [0b0110, 0b1001, 0b1001, 0b1001, 0b1001, 0b1001, 0b0110],
        _ => [0; 7],
    }
}

fn draw_glyph_scaled(
    buf: &mut [u8; 32 * 32 * 4],
    ch: char,
    pos: (i32, i32),
    scale: (i32, i32),
    color: [u8; 4],
    narrow: bool,
) {
    let (x0, y0) = pos;
    let (sx, sy) = scale;
    let rows = if narrow {
        glyph_4x7_narrow(ch)
    } else {
        glyph_5x7(ch)
    };
    let cols = if narrow { 4 } else { 5 };
    for (r, &bits) in rows.iter().enumerate() {
        for c in 0..cols {
            let bit = (bits >> (cols - 1 - c)) & 1;
            if bit != 0 {
                for dy in 0..sy {
                    for dx in 0..sx {
                        let px = x0 + c * sx + dx;
                        let py = y0 + (r as i32) * sy + dy;
                        if (0..32).contains(&px) && (0..32).contains(&py) {
                            let idx = ((py as usize) * 32 + (px as usize)) * 4;
                            buf[idx..idx + 4].copy_from_slice(&color);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tray_icon_pixel_renderer_variants() {
        let icon_49 = render_battery_icon_rgba(Some(49), false, false, true);
        let icon_100 = render_battery_icon_rgba(Some(100), true, false, true);
        let icon_low = render_battery_icon_rgba(Some(8), false, false, true);
        let icon_sleep = render_battery_icon_rgba(None, false, true, false);

        assert_eq!(icon_49.len(), 32 * 32 * 4);
        assert_ne!(icon_49, icon_100);
        assert_ne!(icon_49, icon_low);
        assert_ne!(icon_49, icon_sleep);

        // Verify corner pixel (0,0) is transparent (rounded icon)
        assert_eq!(icon_49[3], 0);
        // Verify bottom progress bar at (5, 27) is Amber (#F59E0B) for 49%
        let idx = (27 * 32 + 5) * 4;
        assert_eq!(&icon_49[idx..idx + 4], &[0xF5, 0x9E, 0x0B, 0xFF]);
        // Verify bottom progress bar at (5, 27) is Obsidian Blue (#3B82F6) when charging
        assert_eq!(&icon_100[idx..idx + 4], &[0x3B, 0x82, 0xF6, 0xFF]);
        // Verify bottom progress bar at (4, 27) is Red (#EF4444) for 8%
        let idx_low = (27 * 32 + 4) * 4;
        assert_eq!(&icon_low[idx_low..idx_low + 4], &[0xEF, 0x44, 0x44, 0xFF]);
    }

    #[test]
    fn test_tray_state_icon_key_and_tooltip() {
        let mut s = TrayViewState::default();
        assert_eq!(s.icon_key(), (None, false, false, false));
        assert!(format_tooltip(&s).contains("Chưa kết nối"));

        let sleep_cold = TrayViewState {
            is_sleeping: true,
            ..Default::default()
        };
        assert!(format_tooltip(&sleep_cold).contains("đang ngủ"));

        s.connected = true;
        s.model_name = "Logitech G PRO X SUPERLIGHT 2".into();
        s.battery_pct = Some(84);
        s.charging = true;
        s.charging_label = "Đang sạc".into();
        s.active_dpi = 800;
        s.active_rate_idx = 5;
        s.active_slot = 1;
        assert_eq!(s.icon_key(), (Some(84), true, false, true));
        let tip = format_tooltip(&s);
        assert!(tip.contains("84% (Đang sạc)"));
        assert!(tip.contains("4000 Hz"));

        // English tooltips
        let en_disc = TrayViewState {
            language: Language::En,
            ..Default::default()
        };
        assert!(format_tooltip(&en_disc).contains("No Logitech mouse connected"));

        let en_sleep = TrayViewState {
            language: Language::En,
            is_sleeping: true,
            ..Default::default()
        };
        assert!(format_tooltip(&en_sleep).contains("Mouse sleeping"));

        let en_active = TrayViewState {
            language: Language::En,
            connected: true,
            model_name: "Logitech G PRO X SUPERLIGHT 2".into(),
            battery_pct: Some(84),
            charging: true,
            charging_label: "Charging".into(),
            active_dpi: 800,
            active_rate_idx: 5,
            active_slot: 1,
            ..Default::default()
        };
        let tip_en = format_tooltip(&en_active);
        assert!(tip_en.contains("Battery: 84% (Charging)"));
        assert!(tip_en.contains("4000 Hz"));
        assert!(tip_en.contains("| P1"));

        let def_en = TrayViewState::default_for_lang(Language::En);
        assert_eq!(def_en.language, Language::En);
        assert_eq!(def_en.charging_label, "Searching for mouse...");
        assert_eq!(def_en.clone(), def_en);
    }

    #[test]
    fn test_tray_100_badge_symmetry() {
        let icon_100 = render_battery_icon_rgba(Some(100), false, false, true);
        let fg = [0xF4, 0xF4, 0xF6, 0xFF];
        // Second '0' top horizontal stroke at y=6..8 spans x=23..27 (right margin >= 3px)
        let p_zero_right = (6 * 32 + 28) * 4;
        assert_ne!(&icon_100[p_zero_right..p_zero_right + 4], &fg);
        let p_zero_stroke = (6 * 32 + 24) * 4;
        assert_eq!(&icon_100[p_zero_stroke..p_zero_stroke + 4], &fg);
        // Gap between first '0' (ends at x=19) and second '0' (starts at x=21) is empty at x=19..21
        let p_gap = (8 * 32 + 19) * 4;
        assert_ne!(&icon_100[p_gap..p_gap + 4], &fg);
    }
}
