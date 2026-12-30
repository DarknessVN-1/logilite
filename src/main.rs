#![windows_subsystem = "windows"]

use logilite::config::{self, AppConfig};
use logilite::dac::worker::{DacCommand, DacEvent, DacSnapshot, DacWorker};
use logilite::ipc::{self, IpcClient, IpcEvent, IpcRequest, SyncPipeHandle};
use logilite::keyboard::layout::polling_rate_label;
use logilite::keyboard::worker::{KbCommand, KbEvent, KeyboardSnapshot, KeyboardWorker};
use logilite::monitor::worker::{MonitorCommand, MonitorEvent, MonitorSnapshot, MonitorWorker};
use logilite::mouse::device::{DeviceSnapshot, HardwareWorker, HwCommand, HwEvent};
use logilite::mouse::profile::report_rate_hz;
use logilite::tray::{self, TrayAction, TrayController, TrayProfileItem, TrayViewState};
use logilite::ui::{
    configure_fonts_and_style, ActiveDevice, AppUiState, KeyboardTab, MonitorTab, MouseTab,
    UiOutputAction,
};
use logilite::win32::{
    self, CloseHandle, CreateMutexW, GetLastError, ERROR_ALREADY_EXISTS, HANDLE,
    INVALID_HANDLE_VALUE,
};
use parking_lot::Mutex;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::windows::WindowAttributesExtWindows;
use winit::window::{Icon, Window, WindowId};

const ORPHAN_EXIT_DELAY: Duration = Duration::from_secs(3);
pub const WINDOW_TITLE: &str = "LogiLite — Industrial Hardware Studio";
const TITLE_BAR_ICON_PX: u32 = 32;
const TASKBAR_ICON_PX: u32 = 64;
const TASKBAR_ALLOWANCE: f64 = 90.0;

struct OwnedMutex(HANDLE);

impl Drop for OwnedMutex {
    fn drop(&mut self) {
        if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

fn parse_device_arg(args: &[String]) -> Option<ActiveDevice> {
    args.iter().find_map(|a| {
        a.strip_prefix("--device=").and_then(|v| {
            if v.eq_ignore_ascii_case("mouse") || v == "0" {
                Some(ActiveDevice::Mouse)
            } else if v.eq_ignore_ascii_case("keyboard") || v.eq_ignore_ascii_case("kb") || v == "1"
            {
                Some(ActiveDevice::Keyboard)
            } else if v.eq_ignore_ascii_case("monitor") || v == "2" {
                Some(ActiveDevice::Monitor)
            } else if v.eq_ignore_ascii_case("audio") || v == "3" {
                Some(ActiveDevice::Audio)
            } else {
                None
            }
        })
    })
}

fn parse_tab_arg(args: &[String]) -> Option<String> {
    args.iter()
        .find_map(|a| a.strip_prefix("--tab=").map(str::to_string))
}

fn build_tray_state(
    mouse_snap: &DeviceSnapshot,
    kb_snap: &KeyboardSnapshot,
    monitor_snap: &MonitorSnapshot,
    dac_snap: &DacSnapshot,
    cfg: &AppConfig,
) -> TrayViewState {
    let mut items = Vec::new();
    let dir_enabled = mouse_snap
        .directory
        .as_ref()
        .map(|d| d.enabled)
        .unwrap_or([true, false, false, false, false]);

    for p in &mouse_snap.profiles {
        let idx = (p.slot as usize).saturating_sub(1).min(4);
        let rate_idx = if mouse_snap.is_wired {
            p.wired_rate_idx
        } else {
            p.wireless_rate_idx
        };
        items.push(TrayProfileItem {
            slot: p.slot,
            name: cfg.profile_names[idx].clone(),
            enabled: dir_enabled[idx],
            dpi: p.active_default_dpi(),
            rate_hz: report_rate_hz(rate_idx),
        });
    }

    let active_prof = mouse_snap
        .profiles
        .iter()
        .find(|p| p.slot == mouse_snap.active_profile_slot);

    let active_dpi = active_prof
        .map(|p| {
            let st_i = (mouse_snap.active_dpi_idx as usize).min(4);
            if p.stages[st_i].enabled {
                p.stages[st_i].dpi_x
            } else {
                p.active_default_dpi()
            }
        })
        .unwrap_or(800);

    let active_rate_idx = active_prof
        .map(|p| {
            if mouse_snap.is_wired {
                p.wired_rate_idx
            } else {
                p.wireless_rate_idx
            }
        })
        .unwrap_or(mouse_snap.live_report_rate_idx);

    let supported_rate_mask = if mouse_snap.is_wired {
        mouse_snap.supported_wired_rate_mask
    } else {
        mouse_snap.supported_wireless_rate_mask
    };

    TrayViewState {
        connected: mouse_snap.connected,
        is_sleeping: mouse_snap.is_sleeping,
        battery_pct: mouse_snap.battery.map(|b| b.percent),
        charging: mouse_snap
            .battery
            .map(|b| b.charging.is_charging())
            .unwrap_or(false),
        charging_label: mouse_snap
            .battery
            .map(|b| b.charging.label().to_string())
            .unwrap_or_else(|| "Đang tìm chuột...".into()),
        active_slot: mouse_snap.active_profile_slot,
        active_dpi,
        active_rate_idx,
        supported_rate_mask,
        surface_mode: mouse_snap.surface_mode,
        lightforce_mode: mouse_snap.lightforce_mode,
        profiles: items,
        kb_connected: kb_snap.connected,
        kb_active_profile: kb_snap.active_profile,
        kb_profile_count: kb_snap.profile_count.clamp(1, 4),
        kb_profile_names: cfg.kb_profile_names.clone(),
        kb_rate_label: polling_rate_label(kb_snap.func.polling_rate_code).to_string(),
        monitor_connected: monitor_snap.connected,
        monitor_active_profile: monitor_snap.active_profile,
        dac_connected: dac_snap.connected,
        dac_active_profile: dac_snap.active_profile,
        dac_profile_names: dac_snap.profiles.iter().map(|p| p.name.clone()).collect(),
    }
}

// =============================================================================
// DAEMON MODE (Zero winit / wgpu / egui footprint — ~1.5-2.5 MB RAM, 0% CPU)
// =============================================================================

enum DaemonMsg {
    Mouse(HwEvent),
    Keyboard(KbEvent),
    Monitor(MonitorEvent),
    Dac(DacEvent),
    Tray(TrayAction),
    Ipc(IpcRequest),
    ClientDisconnected,
}

struct ActivePipeWriter {
    pipe: SyncPipeHandle,
    write_ev: SyncPipeHandle,
}

fn push_ipc_event(client_slot: &Arc<Mutex<Option<ActivePipeWriter>>>, ev: &IpcEvent) -> bool {
    let Ok(bytes) = ipc::encode_frame(ev) else {
        return true;
    };
    let mut guard = client_slot.lock();
    if let Some(writer) = guard.as_ref() {
        if ipc::overlapped_write_all(writer.pipe.0, writer.write_ev.0, &bytes).is_err() {
            unsafe {
                win32::CancelIoEx(writer.pipe.0, std::ptr::null_mut());
            }
            *guard = None;
            return false;
        }
    }
    true
}

fn daemon_has_client(client_slot: &Arc<Mutex<Option<ActivePipeWriter>>>) -> bool {
    client_slot.lock().is_some()
}

fn send_ipc_if_connected(
    client_slot: &Arc<Mutex<Option<ActivePipeWriter>>>,
    build_ev: impl FnOnce() -> IpcEvent,
) -> bool {
    if !daemon_has_client(client_slot) {
        return true;
    }
    let ev = build_ev();
    push_ipc_event(client_slot, &ev)
}

fn broadcast_autostart_change(active_client: &Arc<Mutex<Option<ActivePipeWriter>>>, enable: bool) {
    match win32::set_autostart(enable) {
        Ok(()) => {
            let _ = send_ipc_if_connected(active_client, || IpcEvent::AutostartUpdated(enable));
            let _ = send_ipc_if_connected(active_client, || IpcEvent::StatusToast {
                is_error: false,
                message: if enable {
                    "Đã bật khởi động ngầm cùng Windows".into()
                } else {
                    "Đã tắt khởi động cùng Windows".into()
                },
            });
        }
        Err(e) => {
            let _ = send_ipc_if_connected(active_client, || IpcEvent::StatusToast {
                is_error: true,
                message: e,
            });
        }
    }
}

fn focus_or_spawn_ui(extra_args: &[String]) {
    if win32::focus_window_by_title(WINDOW_TITLE) {
        return;
    }
    let mut owned = Vec::with_capacity(1 + extra_args.len());
    owned.push("--ui");
    for a in extra_args {
        owned.push(a.as_str());
    }
    let _ = win32::spawn_self_with_args(&owned);
}

fn run_daemon(start_minimized: bool, extra_ui_args: Vec<String>) {
    let mutex_name = win32::to_wide_null("Local\\LogiLite_SingleInstance_Mutex");
    let _mutex_guard =
        OwnedMutex(unsafe { CreateMutexW(std::ptr::null_mut(), 1, mutex_name.as_ptr()) });
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        if !start_minimized
            && !win32::focus_window_by_title(WINDOW_TITLE)
            && !ipc::send_focus_request_if_running()
        {
            tray::try_wake_existing_instance();
        }
        return;
    }

    win32::enable_per_monitor_dpi();
    let mut cfg = config::load_config();
    let mut mouse_snap = DeviceSnapshot::default();
    let mut kb_snap = KeyboardSnapshot::default();
    let mut monitor_snap = MonitorSnapshot::default();
    let mut dac_snap = DacSnapshot::default();
    let mut last_tray = build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);

    let (tx, rx) = mpsc::channel::<DaemonMsg>();

    let tx_mouse = tx.clone();
    let mut mouse_worker = HardwareWorker::spawn(move |ev| {
        let _ = tx_mouse.send(DaemonMsg::Mouse(ev));
    });

    let tx_kb = tx.clone();
    let mut kb_worker = KeyboardWorker::spawn(move |ev| {
        let _ = tx_kb.send(DaemonMsg::Keyboard(ev));
    });

    let tx_monitor = tx.clone();
    let mut monitor_worker = MonitorWorker::spawn(move |ev| {
        let _ = tx_monitor.send(DaemonMsg::Monitor(ev));
    });

    let tx_dac = tx.clone();
    let mut dac_worker = DacWorker::spawn(move |ev| {
        let _ = tx_dac.send(DaemonMsg::Dac(ev));
    });

    let tx_tray = tx.clone();
    let mut tray_ctrl = TrayController::spawn(last_tray.clone(), move |act| {
        let _ = tx_tray.send(DaemonMsg::Tray(act));
    });

    let active_client: Arc<Mutex<Option<ActivePipeWriter>>> = Arc::new(Mutex::new(None));
    let stop_ev = SyncPipeHandle(ipc::new_manual_event());
    let connect_ev = SyncPipeHandle(ipc::new_manual_event());

    let tx_ipc = tx.clone();
    let client_for_server = Arc::clone(&active_client);
    let stop_for_server = stop_ev;
    let connect_for_server = connect_ev;
    let ipc_handle = std::thread::Builder::new()
        .name("logilite-ipc-server".into())
        .spawn(move || {
            let stop_h = stop_for_server;
            let conn_h = connect_for_server;
            let s_ev = stop_h.0;
            let c_ev = conn_h.0;
            loop {
                if unsafe { win32::WaitForSingleObject(s_ev, 0) } == win32::WAIT_OBJECT_0 {
                    break;
                }
                let Ok(pipe) = ipc::create_overlapped_pipe_server() else {
                    std::thread::sleep(Duration::from_millis(200));
                    continue;
                };
                match ipc::accept_pipe_client(pipe, c_ev, s_ev) {
                    Ok(true) => {
                        let write_ev = ipc::new_manual_event();
                        let read_ev = ipc::new_manual_event();
                        if write_ev.is_null() || read_ev.is_null() {
                            ipc::close_handle(write_ev);
                            ipc::close_handle(read_ev);
                            ipc::disconnect_and_close_pipe(pipe);
                            continue;
                        }
                        {
                            let mut guard = client_for_server.lock();
                            *guard = Some(ActivePipeWriter {
                                pipe: SyncPipeHandle(pipe),
                                write_ev: SyncPipeHandle(write_ev),
                            });
                        }

                        let mut quit_after = false;
                        while let Ok(req) =
                            ipc::read_pipe_frame::<IpcRequest>(pipe, read_ev, Some(s_ev))
                        {
                            let is_quit = matches!(req, IpcRequest::QuitDaemon);
                            let _ = tx_ipc.send(DaemonMsg::Ipc(req));
                            if is_quit {
                                quit_after = true;
                                break;
                            }
                        }

                        {
                            let mut guard = client_for_server.lock();
                            *guard = None;
                        }
                        ipc::close_handle(write_ev);
                        ipc::close_handle(read_ev);
                        ipc::disconnect_and_close_pipe(pipe);
                        let _ = tx_ipc.send(DaemonMsg::ClientDisconnected);
                        if quit_after {
                            break;
                        }
                    }
                    Ok(false) => {
                        ipc::disconnect_and_close_pipe(pipe);
                        break;
                    }
                    Err(_) => {
                        ipc::disconnect_and_close_pipe(pipe);
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        })
        .expect("spawn ipc server");

    if start_minimized {
        win32::trim_working_set();
    } else {
        focus_or_spawn_ui(&extra_ui_args);
    }

    let mut running = true;
    let mut hidden_notice_shown = false;
    let mut last_metrics_at = Instant::now();
    while running {
        let client_connected = daemon_has_client(&active_client);
        let msg = if client_connected {
            match rx.recv_timeout(Duration::from_secs(3)) {
                Ok(m) => Some(m),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        } else {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            }
        };

        if let Some(m) = msg {
            match m {
                DaemonMsg::Mouse(hw_ev) => match hw_ev {
                    HwEvent::Snapshot(snap) => {
                        mouse_snap = *snap;
                        if !send_ipc_if_connected(&active_client, || {
                            IpcEvent::MouseSnapshot(Box::new(mouse_snap.clone()))
                        }) {
                            kb_worker.send(KbCommand::SetDebugLiveTravel(false));
                        }
                        let next_tray =
                            build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);
                        if next_tray != last_tray {
                            last_tray = next_tray.clone();
                            tray_ctrl.update(next_tray);
                        }
                    }
                    HwEvent::BatteryUpdated {
                        battery,
                        is_sleeping,
                        is_wired,
                        connected,
                    } => {
                        mouse_snap.battery = battery;
                        mouse_snap.is_sleeping = is_sleeping;
                        mouse_snap.is_wired = is_wired;
                        mouse_snap.connected = connected;
                        let _ = send_ipc_if_connected(&active_client, || {
                            IpcEvent::MouseSnapshot(Box::new(mouse_snap.clone()))
                        });
                        let next_tray =
                            build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);
                        if next_tray != last_tray {
                            last_tray = next_tray.clone();
                            tray_ctrl.update(next_tray);
                        }
                    }
                    HwEvent::Toast { is_error, message } => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::StatusToast {
                            is_error,
                            message,
                        });
                    }
                    HwEvent::Busy(b) => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::MouseBusy(b));
                    }
                },
                DaemonMsg::Keyboard(kb_ev) => match kb_ev {
                    KbEvent::Snapshot(snap) => {
                        kb_snap = *snap;
                        if !send_ipc_if_connected(&active_client, || {
                            IpcEvent::KeyboardSnapshot(Box::new(kb_snap.clone()))
                        }) {
                            kb_worker.send(KbCommand::SetDebugLiveTravel(false));
                        }
                        let next_tray =
                            build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);
                        if next_tray != last_tray {
                            last_tray = next_tray.clone();
                            tray_ctrl.update(next_tray);
                        }
                    }
                    KbEvent::LiveTravel {
                        key_idx,
                        depth_um,
                        calib_state,
                    } => {
                        if !send_ipc_if_connected(&active_client, || IpcEvent::LiveTravel {
                            key_idx,
                            depth_um,
                            calib_state,
                        }) {
                            kb_worker.send(KbCommand::SetDebugLiveTravel(false));
                        }
                    }
                    KbEvent::Toast { is_error, message } => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::StatusToast {
                            is_error,
                            message,
                        });
                    }
                    KbEvent::Busy(b) => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::KeyboardBusy(b));
                    }
                },
                DaemonMsg::Monitor(monitor_ev) => match monitor_ev {
                    MonitorEvent::Snapshot(snap) => {
                        monitor_snap = *snap;
                        let _ = send_ipc_if_connected(&active_client, || {
                            IpcEvent::MonitorSnapshot(Box::new(monitor_snap.clone()))
                        });
                        let next_tray =
                            build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);
                        if next_tray != last_tray {
                            last_tray = next_tray.clone();
                            tray_ctrl.update(next_tray);
                        }
                    }
                    MonitorEvent::Toast { is_error, message } => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::StatusToast {
                            is_error,
                            message,
                        });
                    }
                    MonitorEvent::Busy(b) => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::MonitorBusy(b));
                    }
                },
                DaemonMsg::Dac(dac_ev) => match dac_ev {
                    DacEvent::Snapshot(snap) => {
                        dac_snap = *snap;
                        let _ = send_ipc_if_connected(&active_client, || {
                            IpcEvent::DacSnapshot(Box::new(dac_snap.clone()))
                        });
                        let next_tray =
                            build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);
                        if next_tray != last_tray {
                            last_tray = next_tray.clone();
                            tray_ctrl.update(next_tray);
                        }
                    }
                    DacEvent::Toast { is_error, message } => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::StatusToast {
                            is_error,
                            message,
                        });
                    }
                    DacEvent::Busy(b) => {
                        let _ = send_ipc_if_connected(&active_client, || IpcEvent::DacBusy(b));
                    }
                },
                DaemonMsg::Tray(act) => match act {
                    TrayAction::ShowWindow => focus_or_spawn_ui(&[]),
                    TrayAction::SwitchProfile(slot) => {
                        mouse_worker.send(HwCommand::SwitchProfile(slot));
                    }
                    TrayAction::SwitchKeyboardProfile(idx) => {
                        kb_worker.send(KbCommand::SwitchProfile(idx));
                    }
                    TrayAction::ApplyMonitorProfile(idx) => {
                        monitor_worker.send(MonitorCommand::ApplyProfile(idx));
                    }
                    TrayAction::ApplyDacProfile(idx) => {
                        dac_worker.send(DacCommand::ApplyProfile(idx));
                    }
                    TrayAction::DisplayChanged => {
                        monitor_worker.send(MonitorCommand::ReconcileConnection);
                    }
                    TrayAction::QuickSetPollingRate(idx) => {
                        mouse_worker.send(HwCommand::QuickSetPollingRate(idx));
                    }
                    TrayAction::SetSurfaceMode(mode) => {
                        mouse_worker.send(HwCommand::SetSurfaceMode(mode));
                    }
                    TrayAction::SetLightforceMode(mode) => {
                        mouse_worker.send(HwCommand::SetLightforceMode(mode));
                    }
                    TrayAction::HardwareTopologyChanged => {
                        mouse_worker.send(HwCommand::ReconcileConnection);
                        kb_worker.send(KbCommand::ReconcileConnection);
                        dac_worker.send(DacCommand::ReconcileConnection);
                        monitor_worker.send(MonitorCommand::ReconcileConnection);
                    }
                    TrayAction::RefreshNow => {
                        mouse_worker.send(HwCommand::RefreshAll);
                        kb_worker.send(KbCommand::RefreshAll);
                        dac_worker.send(DacCommand::RefreshAll);
                        monitor_worker.send(MonitorCommand::RefreshAll);
                    }
                    TrayAction::ToggleAutostart(enable) => {
                        broadcast_autostart_change(&active_client, enable);
                    }
                    TrayAction::Quit => {
                        running = false;
                    }
                },
                DaemonMsg::Ipc(req) => match req {
                    IpcRequest::GetFullState => {
                        let (priv_b, ws_b) = win32::current_process_memory_bytes();
                        let _ = push_ipc_event(
                            &active_client,
                            &IpcEvent::FullState {
                                mouse: Box::new(mouse_snap.clone()),
                                keyboard: Box::new(kb_snap.clone()),
                                monitor: Box::new(monitor_snap.clone()),
                                dac: Box::new(dac_snap.clone()),
                                config: cfg.clone(),
                                daemon_private_bytes: priv_b,
                                daemon_working_set: ws_b,
                            },
                        );
                        last_metrics_at = Instant::now();
                    }
                    IpcRequest::FocusUi => {
                        focus_or_spawn_ui(&[]);
                    }
                    IpcRequest::Mouse(cmd) => {
                        mouse_worker.send(cmd);
                    }
                    IpcRequest::Keyboard(cmd) => {
                        kb_worker.send(cmd);
                    }
                    IpcRequest::Monitor(cmd) => {
                        monitor_worker.send(cmd);
                    }
                    IpcRequest::Dac(cmd) => {
                        dac_worker.send(cmd);
                    }
                    IpcRequest::SaveConfig(next_cfg) => {
                        cfg = next_cfg;
                        if let Err(e) = config::save_config(&cfg) {
                            let _ = push_ipc_event(
                                &active_client,
                                &IpcEvent::StatusToast {
                                    is_error: true,
                                    message: e,
                                },
                            );
                        } else {
                            let _ = push_ipc_event(
                                &active_client,
                                &IpcEvent::ConfigUpdated(cfg.clone()),
                            );
                        }
                        let next_tray =
                            build_tray_state(&mouse_snap, &kb_snap, &monitor_snap, &dac_snap, &cfg);
                        if next_tray != last_tray {
                            last_tray = next_tray.clone();
                            tray_ctrl.update(next_tray);
                        }
                    }
                    IpcRequest::SetLiveTravel(enabled) => {
                        kb_worker.send(KbCommand::SetDebugLiveTravel(enabled));
                    }
                    IpcRequest::SetAutostart(enabled) => {
                        broadcast_autostart_change(&active_client, enabled);
                    }
                    IpcRequest::UiHidden => {
                        if !hidden_notice_shown {
                            hidden_notice_shown = true;
                            tray_ctrl.notify_hidden();
                        }
                    }
                    IpcRequest::QuitDaemon => {
                        running = false;
                    }
                },
                DaemonMsg::ClientDisconnected => {
                    kb_worker.send(KbCommand::SetDebugLiveTravel(false));
                    win32::trim_working_set();
                }
            }
        }

        if running
            && daemon_has_client(&active_client)
            && last_metrics_at.elapsed() >= Duration::from_secs(3)
        {
            let (priv_b, ws_b) = win32::current_process_memory_bytes();
            let _ = push_ipc_event(
                &active_client,
                &IpcEvent::DaemonMetrics {
                    private_bytes: priv_b,
                    working_set: ws_b,
                },
            );
            last_metrics_at = Instant::now();
        }
    }

    kb_worker.send(KbCommand::SetDebugLiveTravel(false));
    ipc::signal_event(stop_ev.0);
    mouse_worker.shutdown();
    kb_worker.shutdown();
    monitor_worker.shutdown();
    dac_worker.shutdown();
    tray_ctrl.shutdown();
    let _ = ipc_handle.join();
    ipc::close_handle(stop_ev.0);
    ipc::close_handle(connect_ev.0);
}

// =============================================================================
// ON-DEMAND UI MODE (`--ui` — DX12 + wgpu + egui, exits cleanly on hide)
// =============================================================================

#[derive(Debug)]
enum UiUserEvent {
    Ipc(Box<IpcEvent>),
    DaemonDisconnected,
}

struct GpuState {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    egui_renderer: egui_wgpu::Renderer,
    egui_state: egui_winit::State,
    egui_ctx: egui::Context,
}

struct UiApp {
    ipc: IpcClient,
    window: Option<Arc<Window>>,
    gpu: Option<GpuState>,
    ui_state: AppUiState,
    next_repaint_at: Option<Instant>,
    resumed_once: bool,
    closing: bool,
}

impl UiApp {
    fn new(
        ipc: IpcClient,
        device_override: Option<ActiveDevice>,
        tab_override: Option<String>,
    ) -> Self {
        let mut ui_state = AppUiState::new();
        if let Some(d) = device_override {
            ui_state.active_device = d;
        }
        if let Some(tab) = tab_override.as_deref() {
            match ui_state.active_device {
                ActiveDevice::Mouse => {
                    ui_state.mouse_tab = match tab {
                        "1" | "buttons" => MouseTab::Buttons,
                        "2" | "scroll" => MouseTab::Scroll,
                        "3" | "system" => MouseTab::DeviceSystem,
                        _ => MouseTab::DpiSensor,
                    };
                }
                ActiveDevice::Keyboard => {
                    ui_state.kb_tab = match tab {
                        "1" | "adv" => KeyboardTab::AdvancedKeys,
                        "2" | "keymap" => KeyboardTab::KeymapMacro,
                        "3" | "rgb" => KeyboardTab::LightingRgb,
                        "4" | "kbsys" | "system" => KeyboardTab::KeyboardSystem,
                        _ => KeyboardTab::ActuationRt,
                    };
                }
                ActiveDevice::Monitor => {
                    ui_state.monitor_tab = match tab {
                        "1" | "gaming" => MonitorTab::Gaming,
                        "2" | "system" => MonitorTab::System,
                        _ => MonitorTab::Picture,
                    };
                }
                ActiveDevice::Audio => {}
            }
        }

        Self {
            ipc,
            window: None,
            gpu: None,
            ui_state,
            next_repaint_at: None,
            resumed_once: false,
            closing: false,
        }
    }

    fn init_window_and_gpu(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() && self.gpu.is_some() {
            return;
        }
        let app_icon = |size: u32| {
            Icon::from_rgba(logilite::icon::render_app_icon(size as usize), size, size).ok()
        };

        let initial_height = event_loop
            .primary_monitor()
            .map(|m| m.size().to_logical::<f64>(m.scale_factor()).height - TASKBAR_ALLOWANCE)
            .unwrap_or(800.0)
            .clamp(600.0, 800.0);

        let attrs = Window::default_attributes()
            .with_title(WINDOW_TITLE)
            .with_inner_size(LogicalSize::new(1240.0, initial_height))
            .with_min_inner_size(LogicalSize::new(1080.0, 600.0))
            .with_visible(true)
            .with_window_icon(app_icon(TITLE_BAR_ICON_PX))
            .with_taskbar_icon(app_icon(TASKBAR_ICON_PX));

        let window = Arc::new(
            event_loop
                .create_window(attrs)
                .expect("create winit window"),
        );

        let dx12 = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..Default::default()
        });
        let surface = dx12
            .create_surface(Arc::clone(&window))
            .expect("create wgpu DX12 surface");

        let adapter = pollster::block_on(dx12.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .or_else(|| {
            pollster::block_on(dx12.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            }))
        })
        .expect("find compatible DX12 GPU or WARP adapter");

        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("logilite-wgpu-device"),
                required_features: wgpu::Features::empty(),
                required_limits:
                    wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .expect("request wgpu device");

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| caps.formats.first().copied())
            .unwrap_or(wgpu::TextureFormat::Bgra8Unorm);

        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let egui_ctx = egui::Context::default();
        configure_fonts_and_style(&egui_ctx);

        let egui_state = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(device.limits().max_texture_dimension_2d as usize),
        );

        let egui_renderer = egui_wgpu::Renderer::new(&device, format, None, 1, false);

        self.gpu = Some(GpuState {
            surface,
            device,
            queue,
            config,
            egui_renderer,
            egui_state,
            egui_ctx,
        });
        self.window = Some(window);

        if let Some(w) = &self.window {
            w.focus_window();
            w.request_redraw();
        }
    }

    fn close_ui_process(&mut self, event_loop: &ActiveEventLoop, quit_daemon: bool) {
        if self.closing {
            return;
        }
        self.closing = true;
        if self.ui_state.flush_pending_config_save() {
            let _ = self
                .ipc
                .send(&IpcRequest::SaveConfig(self.ui_state.config.clone()));
        }
        if self.ui_state.kb_live_travel_enabled {
            let _ = self.ipc.send(&IpcRequest::SetLiveTravel(false));
            self.ui_state.kb_live_travel_enabled = false;
        }
        let farewell = if quit_daemon {
            IpcRequest::QuitDaemon
        } else {
            IpcRequest::UiHidden
        };
        let _ = self.ipc.send(&farewell);
        if let Some(gpu) = self.gpu.as_ref() {
            gpu.device.poll(wgpu::Maintain::Wait);
        }
        self.gpu = None;
        self.window = None;
        event_loop.exit();
    }

    fn render_frame(&mut self, event_loop: &ActiveEventLoop) {
        let (Some(window), Some(gpu)) = (&self.window, &mut self.gpu) else {
            return;
        };
        if window.is_minimized() == Some(true) || gpu.config.width == 0 || gpu.config.height == 0 {
            return;
        }

        let raw_input = gpu.egui_state.take_egui_input(window);
        let mut ui_actions = Vec::new();
        let full_output = gpu.egui_ctx.run(raw_input, |ctx| {
            ui_actions = self.ui_state.render(ctx);
        });

        gpu.egui_state
            .handle_platform_output(window, full_output.platform_output);

        let delay = full_output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map(|v| v.repaint_delay)
            .unwrap_or(Duration::MAX);
        self.next_repaint_at = if delay == Duration::ZERO {
            Some(Instant::now())
        } else if delay < Duration::from_secs(60) {
            Some(Instant::now() + delay)
        } else {
            None
        };

        for (id, delta) in &full_output.textures_delta.set {
            gpu.egui_renderer
                .update_texture(&gpu.device, &gpu.queue, *id, delta);
        }

        let tris = gpu
            .egui_ctx
            .tessellate(full_output.shapes, full_output.pixels_per_point);
        let screen_desc = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [gpu.config.width, gpu.config.height],
            pixels_per_point: full_output.pixels_per_point,
        };

        let mut surface_needs_redraw = false;
        match gpu.surface.get_current_texture() {
            Ok(frame) => {
                let view = frame
                    .texture
                    .create_view(&wgpu::TextureViewDescriptor::default());
                let mut encoder =
                    gpu.device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("logilite-encoder"),
                        });

                gpu.egui_renderer.update_buffers(
                    &gpu.device,
                    &gpu.queue,
                    &mut encoder,
                    &tris,
                    &screen_desc,
                );

                {
                    let rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("logilite-egui-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: &view,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color {
                                    r: 21.0 / 255.0,
                                    g: 22.0 / 255.0,
                                    b: 25.0 / 255.0,
                                    a: 1.0,
                                }),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        occlusion_query_set: None,
                        timestamp_writes: None,
                    });
                    let mut rpass_static = rpass.forget_lifetime();
                    gpu.egui_renderer
                        .render(&mut rpass_static, &tris, &screen_desc);
                }

                gpu.queue.submit(Some(encoder.finish()));
                frame.present();
            }
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                let size = window.inner_size();
                if size.width > 0 && size.height > 0 {
                    gpu.config.width = size.width;
                    gpu.config.height = size.height;
                }
                gpu.surface.configure(&gpu.device, &gpu.config);
                surface_needs_redraw = true;
            }
            Err(_) => {}
        }

        for id in &full_output.textures_delta.free {
            gpu.egui_renderer.free_texture(id);
        }

        if surface_needs_redraw {
            window.request_redraw();
        }

        for act in ui_actions {
            match act {
                UiOutputAction::Mouse(cmd) => {
                    let _ = self.ipc.send(&IpcRequest::Mouse(cmd));
                }
                UiOutputAction::Keyboard(cmd) => {
                    let _ = self.ipc.send(&IpcRequest::Keyboard(cmd));
                }
                UiOutputAction::Monitor(cmd) => {
                    let _ = self.ipc.send(&IpcRequest::Monitor(cmd));
                }
                UiOutputAction::Dac(cmd) => {
                    let _ = self.ipc.send(&IpcRequest::Dac(cmd));
                }
                UiOutputAction::SaveConfig(cfg) => {
                    let _ = self.ipc.send(&IpcRequest::SaveConfig(cfg));
                }
                UiOutputAction::SetLiveTravel(en) => {
                    let _ = self.ipc.send(&IpcRequest::SetLiveTravel(en));
                }
                UiOutputAction::SetAutostart(en) => {
                    let _ = self.ipc.send(&IpcRequest::SetAutostart(en));
                }
                UiOutputAction::HideToTray => {
                    self.close_ui_process(event_loop, false);
                    break;
                }
                UiOutputAction::QuitDaemon => {
                    self.close_ui_process(event_loop, true);
                    break;
                }
            }
        }
    }
}

impl ApplicationHandler<UiUserEvent> for UiApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.resumed_once {
            return;
        }
        self.resumed_once = true;
        self.init_window_and_gpu(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UiUserEvent) {
        match event {
            UiUserEvent::DaemonDisconnected => {
                self.close_ui_process(event_loop, false);
            }
            UiUserEvent::Ipc(ev) => {
                match *ev {
                    IpcEvent::FullState {
                        mouse,
                        keyboard,
                        monitor,
                        dac,
                        config,
                        daemon_private_bytes,
                        daemon_working_set,
                    } => {
                        self.ui_state.apply_config(config);
                        self.ui_state.apply_mouse_snapshot(*mouse);
                        self.ui_state.apply_keyboard_snapshot(*keyboard);
                        self.ui_state.apply_monitor_snapshot(*monitor);
                        self.ui_state.apply_dac_snapshot(*dac);
                        self.ui_state.daemon_private_bytes = daemon_private_bytes;
                        self.ui_state.daemon_working_set = daemon_working_set;
                    }
                    IpcEvent::MouseSnapshot(mouse) => {
                        self.ui_state.apply_mouse_snapshot(*mouse);
                    }
                    IpcEvent::KeyboardSnapshot(kb) => {
                        self.ui_state.apply_keyboard_snapshot(*kb);
                    }
                    IpcEvent::MonitorSnapshot(monitor) => {
                        self.ui_state.apply_monitor_snapshot(*monitor);
                    }
                    IpcEvent::DacSnapshot(dac) => {
                        self.ui_state.apply_dac_snapshot(*dac);
                    }
                    IpcEvent::DacBusy(b) => {
                        self.ui_state.set_dac_busy(b);
                    }
                    IpcEvent::MonitorBusy(b) => {
                        self.ui_state.set_monitor_busy(b);
                    }
                    IpcEvent::MouseBusy(b) => {
                        self.ui_state.set_mouse_busy(b);
                    }
                    IpcEvent::KeyboardBusy(b) => {
                        self.ui_state.set_kb_busy(b);
                    }
                    IpcEvent::ConfigUpdated(cfg) => {
                        self.ui_state.apply_config(cfg);
                    }
                    IpcEvent::AutostartUpdated(enabled) => {
                        self.ui_state.autostart_enabled = enabled;
                    }
                    IpcEvent::LiveTravel {
                        key_idx,
                        depth_um,
                        calib_state,
                    } => {
                        self.ui_state
                            .apply_live_travel(key_idx, depth_um, calib_state);
                    }
                    IpcEvent::StatusToast { is_error, message } => {
                        self.ui_state.set_toast(is_error, message);
                    }
                    IpcEvent::DaemonMetrics {
                        private_bytes,
                        working_set,
                    } => {
                        let shown = self.ui_state.daemon_ram_label();
                        self.ui_state.daemon_private_bytes = private_bytes;
                        self.ui_state.daemon_working_set = working_set;
                        if self.ui_state.daemon_ram_label() == shown {
                            return;
                        }
                    }
                }
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        match &event {
            WindowEvent::CloseRequested => {
                if !self.ui_state.confirm_close() {
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                    return;
                }
                self.close_ui_process(event_loop, !self.ui_state.config.minimize_to_tray);
                return;
            }
            WindowEvent::Resized(new_size) => {
                if let Some(gpu) = &mut self.gpu {
                    if new_size.width > 0 && new_size.height > 0 {
                        gpu.config.width = new_size.width;
                        gpu.config.height = new_size.height;
                        gpu.surface.configure(&gpu.device, &gpu.config);
                        if let Some(w) = &self.window {
                            w.request_redraw();
                        }
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.render_frame(event_loop);
                return;
            }
            _ => {}
        }

        if let (Some(window), Some(gpu)) = (&self.window, &mut self.gpu) {
            let resp = gpu.egui_state.on_window_event(window, &event);
            if resp.repaint {
                window.request_redraw();
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(at) = self.next_repaint_at {
            if Instant::now() >= at {
                self.next_repaint_at = None;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(at));
                return;
            }
        }
        event_loop.set_control_flow(ControlFlow::Wait);
    }
}

fn run_ui(device_override: Option<ActiveDevice>, tab_override: Option<String>) {
    let ui_mutex_name = win32::to_wide_null("Local\\LogiLite_UiWindow_Mutex");
    let _ui_guard =
        OwnedMutex(unsafe { CreateMutexW(std::ptr::null_mut(), 1, ui_mutex_name.as_ptr()) });
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        win32::focus_window_by_title(WINDOW_TITLE);
        return;
    }

    let ipc = match IpcClient::connect_or_spawn_daemon() {
        Ok(c) => c,
        Err(e) => {
            let dir = config::app_data_dir();
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(
                dir.join("crash.log"),
                format!("IPC connect failed: {}\n", e),
            );
            return;
        }
    };

    let event_loop = EventLoop::<UiUserEvent>::with_user_event()
        .build()
        .expect("build winit event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let proxy_ev = event_loop.create_proxy();
    let proxy_disc = event_loop.create_proxy();
    let _reader_thread = ipc.spawn_reader(
        move |ev| {
            let _ = proxy_ev.send_event(UiUserEvent::Ipc(Box::new(ev)));
        },
        move || {
            let _ = proxy_disc.send_event(UiUserEvent::DaemonDisconnected);
            std::thread::sleep(ORPHAN_EXIT_DELAY);
            std::process::exit(0);
        },
    );
    let _ = ipc.send(&IpcRequest::GetFullState);

    let mut app = UiApp::new(ipc, device_override, tab_override);
    let _ = event_loop.run_app(&mut app);
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        let dir = config::app_data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("crash.log"), format!("{}\n", info));
    }));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let is_ui = args.iter().any(|a| a == "--ui");
    let start_minimized = args.iter().any(|a| a == "--minimized");
    let device_override = parse_device_arg(&args);
    let tab_override = parse_tab_arg(&args);

    if is_ui {
        run_ui(device_override, tab_override);
    } else {
        let forward_args: Vec<String> = args
            .into_iter()
            .filter(|a| a.starts_with("--device=") || a.starts_with("--tab="))
            .collect();
        run_daemon(start_minimized, forward_args);
    }
}
