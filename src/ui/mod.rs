pub mod audio_views;
pub mod keyboard_views;
pub mod monitor_views;
pub mod mouse_views;
pub mod theme;
pub mod widgets;

pub use theme::configure_fonts_and_style;

use crate::config::{self, AppConfig};
use crate::dac::eq::EqTuning;
use crate::dac::options::DacOptions;
use crate::dac::worker::{DacCommand, DacSnapshot};
use crate::keyboard::layout::{
    key_name_by_matrix, lighting_effect_label, polling_rate_label, KEY_A, KEY_C, KEY_CAPS, KEY_D,
    KEY_LSHIFT, KEY_RT_BTN, KEY_W, MIX87_KEYS, WASD_KEYS,
};
use crate::keyboard::protocol::{
    extract_socd_pairs, DksSlot, KbFuncConfig, KbMacro, KeyTrigger, MtSlot, SocdPair, TglSlot,
    MAX_LAYERS,
};
use crate::keyboard::worker::{KbCommand, KeyboardSnapshot};
use crate::monitor::picture::{preset_label, MonitorState, PROFILE_NAMES};
use crate::monitor::worker::{MonitorCommand, MonitorSnapshot};
use crate::mouse::device::{DeviceSnapshot, HwCommand};
use crate::mouse::profile::{report_rate_hz, OnboardProfile, ProfileDirectory};
use crate::win32;
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, Sense, Stroke, StrokeKind,
    Vec2,
};
use std::time::{Duration, Instant};
use theme::*;
use widgets::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveDevice {
    Mouse,
    Keyboard,
    Monitor,
    Audio,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioTab {
    Eq,
    Dac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorTab {
    Picture,
    Gaming,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseTab {
    DpiSensor,
    Buttons,
    Scroll,
    DeviceSystem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardTab {
    ActuationRt,
    AdvancedKeys,
    KeymapMacro,
    LightingRgb,
    KeyboardSystem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonActionCategory {
    Mouse,
    DpiProfile,
    Media,
    Keyboard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvKeySubMode {
    Socd,
    Dks,
    Mt,
    Tgl,
}

#[derive(Debug, Clone)]
pub enum UiOutputAction {
    Mouse(HwCommand),
    Keyboard(KbCommand),
    Monitor(MonitorCommand),
    Dac(DacCommand),
    SaveConfig(AppConfig),
    SetLiveTravel(bool),
    SetAutostart(bool),
    HideToTray,
    QuitDaemon,
}

pub fn func_equal_ignoring_debug(a: &KbFuncConfig, b: &KbFuncConfig) -> bool {
    let mut aa = a.clone();
    let mut bb = b.clone();
    aa.debug_mode = false;
    bb.debug_mode = false;
    aa == bb
}

pub struct AppUiState {
    pub config: AppConfig,
    pub active_device: ActiveDevice,
    pub mouse_tab: MouseTab,
    pub kb_tab: KeyboardTab,

    // Logitech SUPERLIGHT 2 state
    pub mouse_snap: DeviceSnapshot,
    pub draft_dir: Option<ProfileDirectory>,
    pub draft_profiles: Vec<OnboardProfile>,
    pub selected_slot: u8,
    pub selected_stage: usize,
    pub selected_button: usize,
    pub action_cat: ButtonActionCategory,
    pub busy_mouse: bool,
    pub autostart_enabled: bool,
    pub win_scroll_lines: u32,
    pub confirm_restore_mouse: Option<Instant>,
    pub force_sync_next_mouse_snapshot: bool,

    // MCHOSE Mix 87-III state
    pub kb_snap: KeyboardSnapshot,
    pub kb_draft_func: KbFuncConfig,
    pub kb_draft_triggers: Vec<KeyTrigger>,
    pub kb_draft_layers: [Vec<[u8; 3]>; MAX_LAYERS],
    pub kb_draft_dks: Vec<DksSlot>,
    pub kb_draft_mt: Vec<MtSlot>,
    pub kb_draft_tgl: Vec<TglSlot>,
    pub kb_draft_colors: Vec<[u8; 3]>,
    pub kb_draft_macros: Vec<KbMacro>,
    pub kb_selected_keys: Vec<u8>,
    pub kb_active_layer: u8,
    pub kb_adv_mode: AdvKeySubMode,
    pub kb_socd_pick_key1: u8,
    pub kb_socd_pick_key2: u8,
    pub kb_socd_pick_prio: u8,
    pub kb_selected_dks_slot: usize,
    pub kb_dks_target_key: u8,
    pub kb_selected_mt_slot: usize,
    pub kb_mt_target_key: u8,
    pub kb_mt_hold_ds: u8,
    pub kb_selected_tgl_slot: usize,
    pub kb_tgl_target_key: u8,
    pub kb_selected_macro: usize,
    pub kb_new_macro_key: u8,
    pub kb_new_macro_delay: u16,
    pub kb_rgb_brush: [u8; 3],
    pub kb_rgb_drag_paint: Option<[u8; 3]>,
    pub kb_live_travel_enabled: bool,
    pub kb_pending_debug_toggle: Option<(bool, Instant)>,
    pub kb_last_travel: Option<(u8, u16, u8, Instant)>,
    pub busy_keyboard: bool,
    pub confirm_restore_kb: Option<Instant>,
    pub force_sync_next_kb_snapshot: bool,

    pub monitor_tab: MonitorTab,
    pub mon_snap: MonitorSnapshot,
    pub mon_draft: MonitorState,
    pub mon_edited_at: Option<Instant>,
    pub busy_monitor: bool,
    pub confirm_restore_monitor: Option<Instant>,
    monitor_needs_refresh: bool,
    monitor_command_pending: bool,

    pub dac_snap: DacSnapshot,
    pub audio_tab: AudioTab,
    pub dac_draft: EqTuning,
    pub dac_options_draft: Option<DacOptions>,
    pub dac_selected_band: Option<usize>,
    pub dac_name_input: String,
    pub dac_edited_at: Option<Instant>,
    pub busy_dac: bool,
    pub dac_command_pending: bool,

    // Shared telemetry / persistence
    pub daemon_private_bytes: u64,
    pub daemon_working_set: u64,
    pub toast: Option<(bool, String, Instant)>,
    confirm_discard_since: Option<(&'static str, Instant)>,
    config_dirty_since: Option<Instant>,
    cached_export_exists: Option<(u8, bool)>,
}

impl Default for AppUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppUiState {
    pub fn new() -> Self {
        let cfg = config::load_config();
        let active_device = match cfg.last_device {
            1 => ActiveDevice::Keyboard,
            2 => ActiveDevice::Monitor,
            3 => ActiveDevice::Audio,
            _ => ActiveDevice::Mouse,
        };
        let mon_snap = MonitorSnapshot::default();
        let kb_snap = KeyboardSnapshot::default();
        let kb_draft_func = kb_snap.func.clone();
        let kb_draft_triggers = kb_snap.triggers.clone();
        let kb_draft_layers = kb_snap.layers.clone();
        let kb_draft_dks = kb_snap.dks_slots.clone();
        let kb_draft_mt = kb_snap.mt_slots.clone();
        let kb_draft_tgl = kb_snap.tgl_slots.clone();
        let kb_draft_colors = kb_snap.per_key_rgb.clone();
        let kb_draft_macros = kb_snap.macros.clone();

        Self {
            config: cfg,
            active_device,
            mouse_tab: MouseTab::DpiSensor,
            kb_tab: KeyboardTab::ActuationRt,
            mouse_snap: DeviceSnapshot::default(),
            draft_dir: None,
            draft_profiles: Vec::new(),
            selected_slot: 1,
            selected_stage: 0,
            selected_button: 0,
            action_cat: ButtonActionCategory::Mouse,
            busy_mouse: false,
            autostart_enabled: win32::is_autostart_enabled(),
            win_scroll_lines: win32::get_windows_scroll_lines(),
            confirm_restore_mouse: None,
            force_sync_next_mouse_snapshot: false,
            kb_snap,
            kb_draft_func,
            kb_draft_triggers,
            kb_draft_layers,
            kb_draft_dks,
            kb_draft_mt,
            kb_draft_tgl,
            kb_draft_colors,
            kb_draft_macros,
            kb_selected_keys: WASD_KEYS.to_vec(),
            kb_active_layer: 0,
            kb_adv_mode: AdvKeySubMode::Socd,
            kb_socd_pick_key1: KEY_A,
            kb_socd_pick_key2: KEY_D,
            kb_socd_pick_prio: 0, // Last Input
            kb_selected_dks_slot: 0,
            kb_dks_target_key: KEY_LSHIFT,
            kb_selected_mt_slot: 0,
            kb_mt_target_key: KEY_CAPS,
            kb_mt_hold_ds: 18, // 180 ms
            kb_selected_tgl_slot: 0,
            kb_tgl_target_key: KEY_C,
            kb_selected_macro: 0,
            kb_new_macro_key: 4, // A
            kb_new_macro_delay: 20,
            kb_rgb_brush: [254, 3, 3],
            kb_rgb_drag_paint: None,
            kb_live_travel_enabled: false,
            kb_pending_debug_toggle: None,
            kb_last_travel: None,
            busy_keyboard: false,
            confirm_restore_kb: None,
            force_sync_next_kb_snapshot: false,
            monitor_tab: MonitorTab::Picture,
            mon_draft: mon_snap.state,
            mon_snap,
            mon_edited_at: None,
            busy_monitor: false,
            confirm_restore_monitor: None,
            monitor_needs_refresh: true,
            monitor_command_pending: false,
            dac_snap: DacSnapshot::default(),
            audio_tab: AudioTab::Eq,
            dac_draft: EqTuning::default(),
            dac_options_draft: None,
            dac_selected_band: None,
            dac_name_input: String::new(),
            dac_edited_at: None,
            busy_dac: false,
            dac_command_pending: false,
            daemon_private_bytes: 0,
            daemon_working_set: 0,
            toast: None,
            confirm_discard_since: None,
            config_dirty_since: None,
            cached_export_exists: None,
        }
    }

    pub fn export_file_exists_cached(&mut self, slot: u8) -> bool {
        if let Some((cached_slot, exists)) = self.cached_export_exists {
            if cached_slot == slot {
                return exists;
            }
        }
        let path = config::app_data_dir().join(format!("profile_P{}_export.json", slot));
        let exists = path.exists();
        self.cached_export_exists = Some((slot, exists));
        exists
    }

    pub fn invalidate_export_cache(&mut self) {
        self.cached_export_exists = None;
    }

    pub fn mark_config_dirty(&mut self) {
        self.config_dirty_since = Some(Instant::now());
    }

    pub fn flush_pending_config_save(&mut self) -> bool {
        if self.config_dirty_since.is_some() {
            self.config_dirty_since = None;
            true
        } else {
            false
        }
    }

    pub fn apply_config(&mut self, cfg: AppConfig) {
        if self.config_dirty_since.is_none() {
            self.config = cfg;
        }
    }

    pub fn discard_mouse_draft(&mut self) {
        self.draft_dir = self.mouse_snap.directory.clone();
        self.draft_profiles = self.mouse_snap.profiles.clone();
        if self.mouse_snap.connected {
            self.selected_slot = self.mouse_snap.active_profile_slot.clamp(1, 5);
            self.selected_stage = (self.mouse_snap.active_dpi_idx as usize).min(4);
        } else if !self
            .draft_profiles
            .iter()
            .any(|p| p.slot == self.selected_slot)
        {
            self.selected_slot = 1;
            self.selected_stage = 0;
        }
        self.set_toast(false, "Đã hủy các thay đổi chưa lưu của chuột".into());
    }

    pub fn discard_kb_draft(&mut self) {
        self.kb_draft_func = self.kb_snap.func.clone();
        self.kb_draft_triggers = self.kb_snap.triggers.clone();
        self.kb_draft_layers = self.kb_snap.layers.clone();
        self.kb_draft_dks = self.kb_snap.dks_slots.clone();
        self.kb_draft_mt = self.kb_snap.mt_slots.clone();
        self.kb_draft_tgl = self.kb_snap.tgl_slots.clone();
        self.kb_draft_colors = self.kb_snap.per_key_rgb.clone();
        self.kb_draft_macros = self.kb_snap.macros.clone();
        self.kb_rgb_drag_paint = None;
        let rgb = &self.kb_snap.func.rgb;
        self.kb_rgb_brush = if [rgb.r, rgb.g, rgb.b] == [0, 0, 0] {
            [254, 3, 3]
        } else {
            [rgb.r, rgb.g, rgb.b]
        };
        self.set_toast(false, "Đã hủy các thay đổi chưa lưu của bàn phím".into());
    }

    pub fn trigger_mouse_save(&mut self, actions: &mut Vec<UiOutputAction>) {
        if let Some(dir) = self.draft_dir.clone() {
            if let Some(bad_slot) = self
                .draft_profiles
                .iter()
                .find_map(|p| (!p.has_left_click()).then_some(p.slot))
            {
                self.set_toast(
                    true,
                    format!(
                        "Cảnh báo: Cấu hình P{} phải giữ ít nhất 1 nút là Chuột trái (Left Click)",
                        bad_slot
                    ),
                );
            } else {
                self.force_sync_next_mouse_snapshot = true;
                actions.push(UiOutputAction::Mouse(HwCommand::SaveProfiles {
                    directory: dir,
                    profiles: self.draft_profiles.clone(),
                    active_slot: self.selected_slot,
                    active_dpi_idx: self.selected_stage as u8,
                }));
            }
        }
    }

    pub fn trigger_kb_save(&mut self, actions: &mut Vec<UiOutputAction>) {
        let cmds = self.collect_kb_save_commands();
        if cmds.is_empty() {
            self.set_toast(
                false,
                "Bàn phím đã đồng bộ sẵn — không có thay đổi mới.".into(),
            );
        } else {
            for cmd in cmds {
                actions.push(UiOutputAction::Keyboard(cmd));
            }
        }
    }

    pub fn set_mouse_busy(&mut self, busy: bool) {
        self.busy_mouse = busy;
        if !busy {
            self.force_sync_next_mouse_snapshot = false;
        }
    }

    pub fn set_kb_busy(&mut self, busy: bool) {
        self.busy_keyboard = busy;
        if !busy {
            self.force_sync_next_kb_snapshot = false;
        }
    }

    pub fn set_monitor_busy(&mut self, busy: bool) {
        self.busy_monitor = busy;
        if !busy && self.monitor_command_pending {
            self.monitor_command_pending = false;
            self.mon_edited_at = None;
        }
        self.sync_monitor_draft();
    }

    fn sync_monitor_draft(&mut self) -> Option<Duration> {
        if let Some(at) = self.mon_edited_at {
            let elapsed = at.elapsed();
            if self.busy_monitor || elapsed < MONITOR_EDIT_HOLD {
                return Some(MONITOR_EDIT_HOLD.saturating_sub(elapsed));
            }
            self.mon_edited_at = None;
        }
        self.mon_draft = self.mon_snap.state;
        None
    }

    pub fn busy_monitor_blocks_input(&self) -> bool {
        self.monitor_command_pending
    }

    pub fn monitor_differs_from_profile(&self) -> bool {
        let snap = &self.mon_snap;
        snap.connected
            && snap
                .profiles
                .get(snap.active_profile)
                .is_some_and(|profile| !profile.matches(&self.mon_draft.picture))
    }

    pub fn apply_monitor_snapshot(&mut self, snap: MonitorSnapshot) {
        self.mon_snap = snap;
        self.sync_monitor_draft();
    }

    pub fn set_dac_busy(&mut self, busy: bool) {
        self.busy_dac = busy;
        if !busy && self.dac_command_pending {
            self.dac_command_pending = false;
            self.dac_edited_at = None;
        }
        self.sync_dac_draft();
    }

    fn sync_dac_draft(&mut self) -> Option<Duration> {
        if let Some(at) = self.dac_edited_at {
            let elapsed = at.elapsed();
            if self.busy_dac || elapsed < MONITOR_EDIT_HOLD {
                return Some(MONITOR_EDIT_HOLD.saturating_sub(elapsed));
            }
            self.dac_edited_at = None;
        }
        self.dac_draft = self.dac_snap.tuning;
        self.dac_options_draft = self.dac_snap.options;
        None
    }

    pub fn dac_differs_from_profile(&self) -> bool {
        self.dac_snap.differs_from_profile(&self.dac_draft)
    }

    pub fn apply_dac_snapshot(&mut self, snap: DacSnapshot) {
        if snap.active_name() == self.dac_name_input.trim() {
            self.dac_name_input.clear();
        }
        self.dac_snap = snap;
        self.sync_dac_draft();
    }

    pub fn select_mouse_slot(&mut self, slot: u8) {
        self.selected_slot = slot;
        self.selected_stage = 0;
        if let Some(p) = self.draft_profiles.iter().find(|p| p.slot == slot) {
            if let Some(idx) = p.stages.iter().position(|s| s.enabled) {
                self.selected_stage = idx;
            }
        }
    }

    pub fn mouse_has_unsaved_changes(&self) -> bool {
        if self.draft_dir != self.mouse_snap.directory {
            return true;
        }
        for dp in &self.draft_profiles {
            let Some(sp) = self.mouse_snap.profiles.iter().find(|p| p.slot == dp.slot) else {
                return true;
            };
            if dp.stages != sp.stages
                || dp.wireless_rate_idx != sp.wireless_rate_idx
                || dp.wired_rate_idx != sp.wired_rate_idx
                || dp.sync_wired_rate != sp.sync_wired_rate
                || dp.default_dpi_idx != sp.default_dpi_idx
                || dp.shift_dpi_idx != sp.shift_dpi_idx
                || dp.power_save_sec != sp.power_save_sec
                || dp.power_off_sec != sp.power_off_sec
                || dp.bhop_timeout_ms != sp.bhop_timeout_ms
                || dp.buttons != sp.buttons
            {
                return true;
            }
        }
        false
    }

    pub fn kb_has_unsaved_changes(&self) -> bool {
        !func_equal_ignoring_debug(&self.kb_draft_func, &self.kb_snap.func)
            || self.kb_draft_triggers != self.kb_snap.triggers
            || self.kb_draft_layers != self.kb_snap.layers
            || self.kb_draft_dks != self.kb_snap.dks_slots
            || self.kb_draft_mt != self.kb_snap.mt_slots
            || self.kb_draft_tgl != self.kb_snap.tgl_slots
            || self.kb_draft_colors != self.kb_snap.per_key_rgb
            || self.kb_draft_macros != self.kb_snap.macros
    }

    pub fn apply_mouse_snapshot(&mut self, snap: DeviceSnapshot) {
        let prev_active_slot = self.mouse_snap.active_profile_slot;
        let prev_active_dpi = self.mouse_snap.active_dpi_idx;
        let was_empty = self.draft_profiles.is_empty();
        let hw_data_changed = snap.profiles != self.mouse_snap.profiles
            || snap.directory != self.mouse_snap.directory;
        let forced = self.force_sync_next_mouse_snapshot && snap.connected && !snap.is_sleeping;
        let should_sync =
            forced || was_empty || hw_data_changed || !self.mouse_has_unsaved_changes();
        let has_edits = !was_empty && self.mouse_has_unsaved_changes();
        let previous = std::mem::replace(&mut self.mouse_snap, snap);
        if should_sync && !forced && has_edits {
            self.rebase_mouse_draft(&previous);
        } else if should_sync {
            self.draft_dir = self.mouse_snap.directory.clone();
            self.draft_profiles = self.mouse_snap.profiles.clone();
            if was_empty || forced || prev_active_slot != self.mouse_snap.active_profile_slot {
                self.selected_slot = self.mouse_snap.active_profile_slot;
            }
            if was_empty
                || forced
                || prev_active_slot != self.mouse_snap.active_profile_slot
                || prev_active_dpi != self.mouse_snap.active_dpi_idx
            {
                self.selected_stage = (self.mouse_snap.active_dpi_idx as usize).min(4);
            }
            self.force_sync_next_mouse_snapshot = false;
        }
    }

    fn rebase_mouse_draft(&mut self, previous: &DeviceSnapshot) {
        if self.draft_dir == previous.directory {
            self.draft_dir = self.mouse_snap.directory.clone();
        }
        for fresh in &self.mouse_snap.profiles {
            let Some(draft) = self
                .draft_profiles
                .iter_mut()
                .find(|p| p.slot == fresh.slot)
            else {
                self.draft_profiles.push(fresh.clone());
                continue;
            };
            let Some(old) = previous.profiles.iter().find(|p| p.slot == fresh.slot) else {
                continue;
            };
            if draft == old {
                *draft = fresh.clone();
                continue;
            }
            let rates =
                |p: &OnboardProfile| (p.wireless_rate_idx, p.wired_rate_idx, p.sync_wired_rate);
            if rates(draft) == rates(old) {
                (
                    draft.wireless_rate_idx,
                    draft.wired_rate_idx,
                    draft.sync_wired_rate,
                ) = rates(fresh);
            }
        }
    }

    pub fn apply_keyboard_snapshot(&mut self, snap: KeyboardSnapshot) {
        let was_disconnected = !self.kb_snap.connected;
        let profile_switched = snap.active_profile != self.kb_snap.active_profile;
        let forced = self.force_sync_next_kb_snapshot && snap.connected;
        let should_sync =
            forced || profile_switched || was_disconnected || !self.kb_has_unsaved_changes();
        let live_debug = snap.debug_mode_active;
        self.kb_snap = snap;
        if let Some((pending, since)) = self.kb_pending_debug_toggle {
            if !self.kb_snap.connected
                || live_debug == pending
                || since.elapsed() > Duration::from_secs(3)
            {
                self.kb_pending_debug_toggle = None;
                self.kb_live_travel_enabled = live_debug;
            }
        } else {
            self.kb_live_travel_enabled = live_debug;
        }
        if should_sync {
            self.kb_draft_func = self.kb_snap.func.clone();
            self.kb_draft_triggers = self.kb_snap.triggers.clone();
            self.kb_draft_layers = self.kb_snap.layers.clone();
            self.kb_draft_dks = self.kb_snap.dks_slots.clone();
            self.kb_draft_mt = self.kb_snap.mt_slots.clone();
            self.kb_draft_tgl = self.kb_snap.tgl_slots.clone();
            self.kb_draft_colors = self.kb_snap.per_key_rgb.clone();
            self.kb_draft_macros = self.kb_snap.macros.clone();
            if was_disconnected || forced || profile_switched {
                let rgb = &self.kb_snap.func.rgb;
                self.kb_rgb_brush = if [rgb.r, rgb.g, rgb.b] == [0, 0, 0] {
                    [254, 3, 3]
                } else {
                    [rgb.r, rgb.g, rgb.b]
                };
            }
            self.force_sync_next_kb_snapshot = false;
        }
    }

    pub fn apply_live_travel(&mut self, key_idx: u8, depth_um: u16, calib_state: u8) {
        self.kb_last_travel = Some((key_idx, depth_um, calib_state, Instant::now()));
    }

    pub fn set_toast(&mut self, is_error: bool, message: String) {
        self.toast = Some((is_error, message, Instant::now()));
    }

    pub fn kb_socd_pairs(&self) -> Vec<SocdPair> {
        extract_socd_pairs(&self.kb_draft_layers[0], &self.kb_draft_triggers)
    }

    pub fn collect_kb_save_commands(&mut self) -> Vec<KbCommand> {
        let mut cmds = Vec::new();
        if self.kb_draft_colors != self.kb_snap.per_key_rgb {
            cmds.push(KbCommand::SavePerKeyColors(self.kb_draft_colors.clone()));
        }
        let adv_or_l0_changed = self.kb_draft_layers[0] != self.kb_snap.layers[0]
            || self.kb_draft_dks != self.kb_snap.dks_slots
            || self.kb_draft_mt != self.kb_snap.mt_slots
            || self.kb_draft_tgl != self.kb_snap.tgl_slots;

        if adv_or_l0_changed {
            cmds.push(KbCommand::SaveAdvanced {
                layer0_keys: self.kb_draft_layers[0].clone(),
                triggers: self.kb_draft_triggers.clone(),
                dks: self.kb_draft_dks.clone(),
                mt: self.kb_draft_mt.clone(),
                tgl: self.kb_draft_tgl.clone(),
            });
        } else if self.kb_draft_triggers != self.kb_snap.triggers {
            cmds.push(KbCommand::SaveTriggers(self.kb_draft_triggers.clone()));
        }

        for l in 1..MAX_LAYERS {
            if self.kb_draft_layers[l] != self.kb_snap.layers[l] {
                cmds.push(KbCommand::SaveLayerKeys {
                    layer: l as u8,
                    keys: self.kb_draft_layers[l].clone(),
                });
            }
        }

        if self.kb_draft_macros != self.kb_snap.macros {
            cmds.push(KbCommand::SaveMacros(self.kb_draft_macros.clone()));
        }
        if !func_equal_ignoring_debug(&self.kb_draft_func, &self.kb_snap.func) {
            let mut func = self.kb_draft_func.clone();
            func.debug_mode = self.kb_live_travel_enabled;
            let update_report_rate = self.kb_draft_func.polling_rate_code
                != self.kb_snap.func.polling_rate_code
                || self.kb_draft_func.tick_rate != self.kb_snap.func.tick_rate;
            cmds.push(KbCommand::SaveFunc {
                func,
                update_report_rate,
            });
        }
        cmds
    }

    pub fn render(&mut self, ctx: &egui::Context) -> Vec<UiOutputAction> {
        let mut actions = Vec::new();

        if let Some((_, _, at)) = &self.toast {
            let elapsed = at.elapsed();
            if elapsed > Duration::from_secs(4) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(
                    Duration::from_secs(4).saturating_sub(elapsed) + Duration::from_millis(20),
                );
            }
        }
        if let Some(at) = self.confirm_restore_mouse {
            let elapsed = at.elapsed();
            if elapsed > Duration::from_secs(6) {
                self.confirm_restore_mouse = None;
            } else {
                ctx.request_repaint_after(
                    Duration::from_secs(6).saturating_sub(elapsed) + Duration::from_millis(20),
                );
            }
        }
        if let Some(at) = self.confirm_restore_kb {
            let elapsed = at.elapsed();
            if elapsed > Duration::from_secs(6) {
                self.confirm_restore_kb = None;
            } else {
                ctx.request_repaint_after(
                    Duration::from_secs(6).saturating_sub(elapsed) + Duration::from_millis(20),
                );
            }
        }

        if let Some(since) = self.config_dirty_since {
            if since.elapsed() >= Duration::from_millis(500) {
                self.config_dirty_since = None;
                actions.push(UiOutputAction::SaveConfig(self.config.clone()));
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }

        if let Some(remaining) = self.sync_monitor_draft() {
            ctx.request_repaint_after(remaining + Duration::from_millis(20));
        }
        if let Some(remaining) = self.sync_dac_draft() {
            ctx.request_repaint_after(remaining + Duration::from_millis(20));
        }
        if self.active_device == ActiveDevice::Monitor && self.monitor_needs_refresh {
            self.monitor_needs_refresh = false;
            actions.push(UiOutputAction::Monitor(MonitorCommand::RefreshAll));
        }

        if self.kb_live_travel_enabled
            && (self.active_device != ActiveDevice::Keyboard
                || self.kb_tab != KeyboardTab::ActuationRt)
        {
            self.kb_live_travel_enabled = false;
            self.kb_pending_debug_toggle = Some((false, Instant::now()));
            actions.push(UiOutputAction::SetLiveTravel(false));
        }

        if self.kb_live_travel_enabled {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        if ctx.input(|i| i.modifiers.ctrl && !i.modifiers.alt && i.key_pressed(egui::Key::S)) {
            match self.active_device {
                ActiveDevice::Mouse if self.mouse_snap.connected && !self.busy_mouse => {
                    self.trigger_mouse_save(&mut actions);
                }
                ActiveDevice::Keyboard if self.kb_snap.connected && !self.busy_keyboard => {
                    self.trigger_kb_save(&mut actions);
                }
                ActiveDevice::Monitor
                    if self.monitor_differs_from_profile() && !self.busy_monitor =>
                {
                    actions.push(UiOutputAction::Monitor(MonitorCommand::SaveProfile(
                        self.mon_snap.active_profile,
                    )));
                }
                ActiveDevice::Audio if self.dac_differs_from_profile() && !self.busy_dac => {
                    actions.push(UiOutputAction::Dac(DacCommand::SaveProfile(
                        self.dac_snap.active_profile,
                    )));
                }
                _ => {}
            }
        }

        egui::SidePanel::left("logilite_left_rail")
            .exact_width(RAIL_WIDTH)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(BG_RAIL))
            .show(ctx, |ui| {
                let rail_height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt("logilite_rail_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.render_left_rail(ui, rail_height, &mut actions);
                    });
            });

        egui::TopBottomPanel::bottom("logilite_footer")
            .exact_height(40.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(BG_BASE)
                    .inner_margin(Margin::symmetric(24, 6)),
            )
            .show(ctx, |ui| {
                self.render_footer(ui, &mut actions);
            });

        egui::TopBottomPanel::top("logilite_top_bar")
            .exact_height(60.0)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(BG_BASE)
                    .inner_margin(Margin::symmetric(24, 10)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui, &mut actions);
            });

        // Main Workspace
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG_BASE)
                    .inner_margin(Margin::symmetric(24, 4)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.active_device {
                        ActiveDevice::Mouse => match self.mouse_tab {
                            MouseTab::DpiSensor => {
                                mouse_views::render_dpi_sensor(self, ui, &mut actions);
                            }
                            MouseTab::Buttons => {
                                mouse_views::render_buttons(self, ui);
                            }
                            MouseTab::Scroll => {
                                mouse_views::render_scroll(self, ui, &mut actions);
                            }
                            MouseTab::DeviceSystem => {
                                mouse_views::render_system(self, ui, &mut actions);
                            }
                        },
                        ActiveDevice::Keyboard => match self.kb_tab {
                            KeyboardTab::ActuationRt => {
                                keyboard_views::render_actuation_rt(self, ui, &mut actions);
                            }
                            KeyboardTab::AdvancedKeys => {
                                keyboard_views::render_advanced_keys(self, ui);
                            }
                            KeyboardTab::KeymapMacro => {
                                keyboard_views::render_keymap_macro(self, ui);
                            }
                            KeyboardTab::LightingRgb => {
                                keyboard_views::render_lighting_rgb(self, ui);
                            }
                            KeyboardTab::KeyboardSystem => {
                                keyboard_views::render_kb_system(self, ui, &mut actions);
                            }
                        },
                        ActiveDevice::Monitor => match self.monitor_tab {
                            MonitorTab::Picture => {
                                monitor_views::render_picture(self, ui, &mut actions);
                            }
                            MonitorTab::Gaming => {
                                monitor_views::render_gaming(self, ui, &mut actions);
                            }
                            MonitorTab::System => {
                                monitor_views::render_system(self, ui, &mut actions);
                            }
                        },
                        ActiveDevice::Audio => match self.audio_tab {
                            AudioTab::Eq => audio_views::render_eq(self, ui, &mut actions),
                            AudioTab::Dac => audio_views::render_dac(self, ui, &mut actions),
                        },
                    });
            });

        if actions.iter().any(|action| {
            matches!(action, UiOutputAction::Monitor(cmd) if match cmd {
                MonitorCommand::Set(setting) => setting.changes_preset(),
                MonitorCommand::RefreshAll => false,
                _ => true,
            })
        }) {
            self.monitor_command_pending = true;
        }
        if actions.iter().any(|action| {
            matches!(
                action,
                UiOutputAction::Dac(
                    DacCommand::ApplyProfile(_)
                        | DacCommand::SaveProfile(_)
                        | DacCommand::ResetProfile(_)
                        | DacCommand::CreateProfile(_)
                        | DacCommand::RenameProfile(..)
                        | DacCommand::DeleteProfile(_)
                        | DacCommand::ResetOptions
                )
            )
        }) {
            self.dac_command_pending = true;
        }

        actions
    }

    fn render_left_rail(
        &mut self,
        ui: &mut egui::Ui,
        rail_height: f32,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let inner = Margin::symmetric(14, 16);
        let content_height = rail_height - inner.sum().y;
        Frame::new().inner_margin(inner).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (mark, _) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                paint_brand_mark(ui.painter(), mark);
                ui.label(sb_text("LogiLite", 16.0, TEXT_PRIMARY));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(plain_text(
                        concat!("v", env!("CARGO_PKG_VERSION")),
                        12.0,
                        TEXT_MUTED,
                    ));
                });
            });

            ui.add_space(12.0);

            // Device Switcher 1: Mouse
            let mouse_selected = self.active_device == ActiveDevice::Mouse;
            let mouse_sub = if self.mouse_snap.is_sleeping {
                "Đang ngủ".to_string()
            } else if !self.mouse_snap.connected {
                "Chưa kết nối".to_string()
            } else {
                let conn = if self.mouse_snap.is_wired {
                    "USB-C"
                } else {
                    "Không dây"
                };
                let hz = report_rate_hz(self.mouse_snap.live_report_rate_idx);
                let hz_s = if hz >= 1000 {
                    format!("{}K", hz / 1000)
                } else {
                    format!("{} Hz", hz)
                };
                format!("{} · {}", conn, hz_s)
            };

            if device_switcher_card(
                ui,
                mouse_selected,
                self.mouse_snap.connected && !self.mouse_snap.is_sleeping,
                "PRO X SUPERLIGHT 2",
                &mouse_sub,
                self.mouse_snap
                    .battery
                    .map(|b| (b.percent, b.charging.is_charging())),
            ) {
                self.active_device = ActiveDevice::Mouse;
                self.config.last_device = 0;
                self.mark_config_dirty();
            }

            ui.add_space(6.0);

            // Device Switcher 2: Keyboard
            let kb_selected = self.active_device == ActiveDevice::Keyboard;
            let kb_sub = if self.kb_snap.connected {
                format!(
                    "USB-C · {}",
                    polling_rate_label(self.kb_snap.func.polling_rate_code)
                )
            } else {
                "Chưa cắm cáp USB-C".into()
            };

            if device_switcher_card(
                ui,
                kb_selected,
                self.kb_snap.connected,
                "MCHOSE Mix 87-III",
                &kb_sub,
                None,
            ) {
                self.active_device = ActiveDevice::Keyboard;
                self.config.last_device = 1;
                self.mark_config_dirty();
            }

            ui.add_space(6.0);

            let monitor_sub = if self.mon_snap.connected {
                format!(
                    "{} Hz · {}",
                    self.mon_snap.refresh_hz,
                    preset_label(self.mon_draft.picture.preset)
                )
            } else {
                "Chưa kết nối".into()
            };
            if device_switcher_card(
                ui,
                self.active_device == ActiveDevice::Monitor,
                self.mon_snap.connected,
                &self.mon_snap.model,
                &monitor_sub,
                None,
            ) {
                self.monitor_needs_refresh = self.active_device != ActiveDevice::Monitor;
                self.active_device = ActiveDevice::Monitor;
                self.config.last_device = 2;
                self.mark_config_dirty();
            }

            ui.add_space(6.0);

            let dac_sub = if self.dac_snap.connected {
                format!("EQ {}", self.dac_snap.active_name())
            } else {
                "Chưa cắm tai nghe".into()
            };
            if device_switcher_card(
                ui,
                self.active_device == ActiveDevice::Audio,
                self.dac_snap.connected,
                "TRN Black Pearl",
                &dac_sub,
                None,
            ) {
                self.active_device = ActiveDevice::Audio;
                self.config.last_device = 3;
                self.mark_config_dirty();
            }

            ui.add_space(14.0);

            match self.active_device {
                ActiveDevice::Mouse => {
                    for (icon, label, tab) in [
                        (NavIcon::Sensor, "Cảm biến & DPI", MouseTab::DpiSensor),
                        (NavIcon::Mouse, "Nút bấm", MouseTab::Buttons),
                        (NavIcon::Scroll, "Con lăn & BHOP", MouseTab::Scroll),
                        (NavIcon::Settings, "Hệ thống", MouseTab::DeviceSystem),
                    ] {
                        if nav_rail_item(ui, icon, label, self.mouse_tab == tab) {
                            self.mouse_tab = tab;
                        }
                    }
                }
                ActiveDevice::Keyboard => {
                    for (icon, label, tab) in [
                        (NavIcon::Travel, "Hành trình & RT", KeyboardTab::ActuationRt),
                        (NavIcon::Layers, "Phím nâng cao", KeyboardTab::AdvancedKeys),
                        (NavIcon::Keys, "Bản đồ & Macro", KeyboardTab::KeymapMacro),
                        (NavIcon::Light, "Đèn RGB", KeyboardTab::LightingRgb),
                        (NavIcon::Settings, "Hệ thống", KeyboardTab::KeyboardSystem),
                    ] {
                        if nav_rail_item(ui, icon, label, self.kb_tab == tab) {
                            self.kb_tab = tab;
                        }
                    }
                }
                ActiveDevice::Monitor => {
                    for (icon, label, tab) in [
                        (NavIcon::Screen, "Hình ảnh", MonitorTab::Picture),
                        (NavIcon::Sensor, "Chơi game", MonitorTab::Gaming),
                        (NavIcon::Settings, "Hệ thống", MonitorTab::System),
                    ] {
                        if nav_rail_item(ui, icon, label, self.monitor_tab == tab) {
                            self.monitor_tab = tab;
                        }
                    }
                }
                ActiveDevice::Audio => {
                    for (icon, label, tab) in [
                        (NavIcon::Curve, "EQ tai nghe", AudioTab::Eq),
                        (NavIcon::Settings, "Cài đặt DAC", AudioTab::Dac),
                    ] {
                        if nav_rail_item(ui, icon, label, self.audio_tab == tab) {
                            self.audio_tab = tab;
                        }
                    }
                }
            }

            // Bottom Onboard Profile Drawer
            let avail_h = content_height - ui.min_rect().height();
            let needed = match self.active_device {
                ActiveDevice::Mouse => 212.0,
                ActiveDevice::Keyboard => {
                    34.0 + 38.0 * f32::from(self.kb_snap.profile_count.clamp(1, 4))
                }
                ActiveDevice::Monitor => 34.0 + 38.0 * PROFILE_NAMES.len() as f32,
                ActiveDevice::Audio => 34.0 + 38.0 * self.dac_snap.profiles.len() as f32,
            };
            if avail_h > needed {
                ui.add_space(avail_h - needed);
            } else {
                ui.add_space(10.0);
            }

            let profiles_title = match self.active_device {
                ActiveDevice::Monitor => "Profile màn hình",
                ActiveDevice::Audio => "Profile EQ",
                _ => "Profile trên thiết bị",
            };
            ui.label(sb_text(profiles_title, 12.0, TEXT_MUTED));
            ui.add_space(2.0);

            match self.active_device {
                ActiveDevice::Mouse => {
                    let dir_enabled = self
                        .draft_dir
                        .as_ref()
                        .map(|d| d.enabled)
                        .unwrap_or([true, false, false, false, false]);
                    for idx in 0..5usize {
                        let slot = (idx + 1) as u8;
                        let is_cur = self.selected_slot == slot;
                        let enabled = dir_enabled[idx];
                        let sub = if enabled {
                            self.draft_profiles
                                .iter()
                                .find(|p| p.slot == slot)
                                .map(|p| {
                                    let r = if self.mouse_snap.is_wired {
                                        p.wired_rate_idx
                                    } else {
                                        p.wireless_rate_idx
                                    };
                                    let hz = report_rate_hz(r);
                                    format!(
                                        "{} · {}",
                                        p.active_default_dpi(),
                                        if hz >= 1000 {
                                            format!("{}K", hz / 1000)
                                        } else {
                                            format!("{}", hz)
                                        }
                                    )
                                })
                                .unwrap_or_else(|| "Bật".into())
                        } else {
                            "Tắt".into()
                        };
                        let (row_clicked, toggled) = profile_rail_row_mouse(
                            ui,
                            &format!("P{}", slot),
                            &self.config.profile_names[idx],
                            &sub,
                            is_cur,
                            enabled,
                            idx > 0 && self.draft_dir.is_some(),
                        );
                        if row_clicked {
                            self.select_mouse_slot(slot);
                            let hw_enabled = self
                                .mouse_snap
                                .directory
                                .as_ref()
                                .map(|d| idx == 0 || d.enabled[idx])
                                .unwrap_or(idx == 0);
                            if self.mouse_snap.active_profile_slot != slot
                                && hw_enabled
                                && self.mouse_snap.connected
                                && !self.busy_mouse
                            {
                                actions.push(UiOutputAction::Mouse(HwCommand::SwitchProfile(slot)));
                            }
                        }
                        if toggled && idx > 0 {
                            if let Some(dir) = self.draft_dir.as_mut() {
                                dir.enabled[idx] = !dir.enabled[idx];
                                dir.enabled[0] = true;
                            }
                        }
                    }
                }
                ActiveDevice::Keyboard => {
                    let count = self.kb_snap.profile_count.clamp(1, 4) as usize;
                    for p in 0..count {
                        let is_cur = self.kb_snap.active_profile == p as u8;
                        let act_mm = self
                            .kb_draft_triggers
                            .get(KEY_W as usize)
                            .map(|t| t.actuation_mm())
                            .unwrap_or(1.5);
                        let sub = if is_cur {
                            format!("{:.2}mm", act_mm)
                        } else {
                            "Sẵn sàng".into()
                        };
                        if profile_rail_row(
                            ui,
                            &format!("P{}", p + 1),
                            &self.config.kb_profile_names[p],
                            &sub,
                            is_cur,
                            true,
                        ) && !is_cur
                            && !self.busy_keyboard
                            && self.confirm_discard(
                                self.kb_has_unsaved_changes(),
                                "Có thay đổi chưa lưu. Nhấn lần nữa để đổi profile và bỏ thay đổi.",
                            )
                        {
                            actions
                                .push(UiOutputAction::Keyboard(KbCommand::SwitchProfile(p as u8)));
                        }
                    }
                }
                ActiveDevice::Monitor => {
                    for (idx, name) in PROFILE_NAMES.iter().enumerate() {
                        let is_cur = self.mon_snap.active_profile == idx;
                        if profile_rail_row(
                            ui,
                            &format!("P{}", idx + 1),
                            name,
                            preset_label(self.mon_snap.profiles[idx].preset),
                            is_cur,
                            true,
                        ) && self.mon_snap.connected
                            && !self.busy_monitor
                            && (!is_cur || self.monitor_differs_from_profile())
                            && self.confirm_discard(
                                self.monitor_differs_from_profile(),
                                "Profile hiện tại đã chỉnh mà chưa lưu. Nhấn lần nữa để bỏ thay đổi.",
                            )
                        {
                            actions
                                .push(UiOutputAction::Monitor(MonitorCommand::ApplyProfile(idx)));
                        }
                    }
                }
                ActiveDevice::Audio => {
                    let mut chosen = None;
                    for (idx, profile) in self.dac_snap.profiles.iter().enumerate() {
                        let used = profile
                            .tuning
                            .bank
                            .bands
                            .iter()
                            .filter(|band| band.gain_raw != 0)
                            .count();
                        let detail = if used == 0 {
                            "Phẳng".to_string()
                        } else {
                            format!("{used} dải")
                        };
                        if profile_rail_row(
                            ui,
                            &format!("P{}", idx + 1),
                            &profile.name,
                            &detail,
                            self.dac_snap.active_profile == idx,
                            true,
                        ) {
                            chosen = Some(idx);
                        }
                    }
                    let dirty = self.dac_differs_from_profile();
                    if let Some(idx) = chosen {
                        if self.dac_snap.connected
                            && !self.busy_dac
                            && (dirty || idx != self.dac_snap.active_profile)
                            && self.confirm_discard(
                                dirty,
                                "EQ hiện tại đã chỉnh mà chưa lưu. Nhấn lần nữa để bỏ thay đổi.",
                            )
                        {
                            actions.push(UiOutputAction::Dac(DacCommand::ApplyProfile(idx)));
                        }
                    }
                }
            }
        });
    }

    fn render_top_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        ui.horizontal_centered(|ui| {
            let (title, profile): (&str, &str) = match self.active_device {
                ActiveDevice::Mouse => (
                    match self.mouse_tab {
                        MouseTab::DpiSensor => "Cảm biến & DPI",
                        MouseTab::Buttons => "Nút bấm",
                        MouseTab::Scroll => "Con lăn & BHOP",
                        MouseTab::DeviceSystem => "Hệ thống",
                    },
                    &self.config.profile_names
                        [(self.selected_slot as usize).saturating_sub(1).min(4)],
                ),
                ActiveDevice::Keyboard => (
                    match self.kb_tab {
                        KeyboardTab::ActuationRt => "Hành trình & Rapid Trigger",
                        KeyboardTab::AdvancedKeys => "Phím nâng cao",
                        KeyboardTab::KeymapMacro => "Bản đồ & Macro",
                        KeyboardTab::LightingRgb => "Đèn RGB",
                        KeyboardTab::KeyboardSystem => "Hệ thống",
                    },
                    &self.config.kb_profile_names[(self.kb_snap.active_profile as usize).min(3)],
                ),
                ActiveDevice::Monitor => (
                    match self.monitor_tab {
                        MonitorTab::Picture => "Hình ảnh",
                        MonitorTab::Gaming => "Chơi game",
                        MonitorTab::System => "Hệ thống",
                    },
                    PROFILE_NAMES
                        .get(self.mon_snap.active_profile)
                        .copied()
                        .unwrap_or_default(),
                ),
                ActiveDevice::Audio => (
                    match self.audio_tab {
                        AudioTab::Eq => "EQ tai nghe",
                        AudioTab::Dac => "Cài đặt DAC",
                    },
                    self.dac_snap.active_name(),
                ),
            };
            ui.label(sb_text(title, 20.0, TEXT_PRIMARY));
            ui.add_space(4.0);
            ui.label(plain_text(profile, 13.0, TEXT_MUTED));
            ui.add_space(8.0);
            if let Some(info) = self.keyboard_tab_summary() {
                status_badge(ui, &info, TEXT_SECONDARY, BG_PANEL);
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (dirty, connected, busy, save_label) = match self.active_device {
                    ActiveDevice::Mouse => (
                        self.mouse_has_unsaved_changes(),
                        self.mouse_snap.connected,
                        self.busy_mouse,
                        "Lưu vào chuột",
                    ),
                    ActiveDevice::Keyboard => (
                        self.kb_has_unsaved_changes(),
                        self.kb_snap.connected,
                        self.busy_keyboard,
                        "Lưu vào phím",
                    ),
                    ActiveDevice::Monitor => (
                        self.monitor_differs_from_profile(),
                        self.mon_snap.connected,
                        self.busy_monitor && self.mon_edited_at.is_none(),
                        "Lưu vào profile",
                    ),
                    ActiveDevice::Audio => (
                        self.dac_differs_from_profile(),
                        self.dac_snap.connected,
                        self.busy_dac && self.dac_edited_at.is_none(),
                        "Lưu vào DAC",
                    ),
                };
                let can_save = dirty && connected && !busy;
                if action_button_primary(ui, can_save, save_label, 126.0) {
                    match self.active_device {
                        ActiveDevice::Mouse => self.trigger_mouse_save(actions),
                        ActiveDevice::Keyboard => self.trigger_kb_save(actions),
                        ActiveDevice::Monitor => actions.push(UiOutputAction::Monitor(
                            MonitorCommand::SaveProfile(self.mon_snap.active_profile),
                        )),
                        ActiveDevice::Audio => actions.push(UiOutputAction::Dac(
                            DacCommand::SaveProfile(self.dac_snap.active_profile),
                        )),
                    }
                }
                if dirty && action_button_secondary(ui, !busy, "Hủy", 54.0) {
                    match self.active_device {
                        ActiveDevice::Mouse => self.discard_mouse_draft(),
                        ActiveDevice::Keyboard => self.discard_kb_draft(),
                        ActiveDevice::Monitor => actions.push(UiOutputAction::Monitor(
                            MonitorCommand::ApplyProfile(self.mon_snap.active_profile),
                        )),
                        ActiveDevice::Audio => actions.push(UiOutputAction::Dac(
                            DacCommand::ApplyProfile(self.dac_snap.active_profile),
                        )),
                    }
                }
                if action_button_secondary(ui, !busy, "Đọc lại", 78.0) {
                    match self.active_device {
                        ActiveDevice::Mouse => {
                            self.force_sync_next_mouse_snapshot = true;
                            actions.push(UiOutputAction::Mouse(HwCommand::RefreshAll));
                        }
                        ActiveDevice::Keyboard => {
                            self.force_sync_next_kb_snapshot = true;
                            actions.push(UiOutputAction::Keyboard(KbCommand::RefreshAll));
                        }
                        ActiveDevice::Monitor => {
                            actions.push(UiOutputAction::Monitor(MonitorCommand::RefreshAll));
                        }
                        ActiveDevice::Audio => {
                            actions.push(UiOutputAction::Dac(DacCommand::RefreshAll));
                        }
                    }
                }
                if busy {
                    status_badge(ui, "Đang xử lý…", TEXT_SECONDARY, BG_PANEL);
                } else if dirty {
                    status_badge(ui, "Chưa lưu", STATUS_AMBER, STATUS_AMBER_DIM);
                } else if connected {
                    status_badge(ui, "Đã đồng bộ", STATUS_GREEN, STATUS_GREEN_DIM);
                }
            });
        });
    }

    fn keyboard_tab_summary(&self) -> Option<String> {
        if self.active_device != ActiveDevice::Keyboard {
            return None;
        }
        let summary = match self.kb_tab {
            KeyboardTab::LightingRgb => {
                let rgb = &self.kb_draft_func.rgb;
                if rgb.brightness == 0 || rgb.effect == 255 {
                    "Đèn đang tắt".to_string()
                } else {
                    format!(
                        "{} · {}%",
                        lighting_effect_label(rgb.effect),
                        rgb.brightness
                    )
                }
            }
            KeyboardTab::AdvancedKeys => {
                let count = |kind: u8| {
                    self.kb_draft_layers[0]
                        .iter()
                        .filter(|k| k[0] == kind)
                        .count()
                };
                format!(
                    "{} SOCD · {} DKS · {} MT · {} TGL",
                    self.kb_socd_pairs().len(),
                    count(144),
                    count(146),
                    count(145)
                )
            }
            _ => {
                let mut triggers = MIX87_KEYS
                    .iter()
                    .filter(|k| k.matrix_idx != KEY_RT_BTN)
                    .filter_map(|k| self.kb_draft_triggers.get(k.matrix_idx as usize));
                let rt_label = if triggers.clone().any(|t| t.is_continuous_rt()) {
                    "RT liên tục"
                } else if triggers.any(|t| t.is_rt()) {
                    "RT bật"
                } else {
                    "RT tắt"
                };
                format!(
                    "{} · {}",
                    polling_rate_label(self.kb_draft_func.polling_rate_code),
                    rt_label
                )
            }
        };
        Some(summary)
    }

    pub fn daemon_ram_label(&self) -> Option<String> {
        (self.daemon_private_bytes > 0).then(|| {
            let ram_mb = (self.daemon_private_bytes as f64) / (1024.0 * 1024.0);
            format!("Chạy ngầm: {:.1} MB RAM", ram_mb)
        })
    }

    pub fn confirm_close(&mut self) -> bool {
        let dirty = (self.mouse_snap.connected && self.mouse_has_unsaved_changes())
            || (self.kb_snap.connected && self.kb_has_unsaved_changes());
        self.confirm_discard(
            dirty,
            "Có thay đổi chưa lưu. Nhấn lần nữa để đóng và bỏ thay đổi.",
        )
    }

    fn confirm_discard(&mut self, dirty: bool, warning: &'static str) -> bool {
        let armed = self.confirm_discard_since.is_some_and(|(armed_for, at)| {
            armed_for == warning && at.elapsed() <= CONFIRM_DISCARD_WINDOW
        });
        if !dirty || armed {
            self.confirm_discard_since = None;
            return true;
        }
        self.confirm_discard_since = Some((warning, Instant::now()));
        self.set_toast(true, warning.into());
        false
    }

    fn render_footer(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if quiet_button(ui, "Thoát hẳn") && self.confirm_close() {
                actions.push(UiOutputAction::QuitDaemon);
            }
            if quiet_button(ui, "Ẩn xuống khay") && self.confirm_close() {
                actions.push(UiOutputAction::HideToTray);
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if let Some((is_err, msg, _)) = &self.toast {
                    let (fg, bg) = if *is_err {
                        (STATUS_RED, STATUS_RED_DIM)
                    } else {
                        (STATUS_GREEN, STATUS_GREEN_DIM)
                    };
                    status_badge(ui, msg, fg, bg);
                } else if let Some(ram) = self.daemon_ram_label() {
                    ui.label(plain_text(&ram, 12.0, TEXT_MUTED));
                }
            });
        });
    }
}

const CHARGING_BLUE: Color32 = Color32::from_rgb(96, 165, 250);
const RAIL_WIDTH: f32 = 248.0;
const MONITOR_EDIT_HOLD: Duration = Duration::from_millis(900);
const CONFIRM_DISCARD_WINDOW: Duration = Duration::from_secs(4);

fn device_switcher_card(
    ui: &mut egui::Ui,
    selected: bool,
    online: bool,
    name: &str,
    sub: &str,
    battery: Option<(u8, bool)>,
) -> bool {
    let avail_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(avail_w, 58.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let painter = ui.painter();
    if selected || resp.hovered() {
        painter.rect(
            rect,
            CARD_RADIUS,
            BG_PANEL,
            Stroke::new(
                1.0_f32,
                if selected {
                    ACCENT_SIGNAL
                } else {
                    BORDER_SUBTLE
                },
            ),
            StrokeKind::Inside,
        );
    }
    painter.text(
        Pos2::new(rect.left() + 12.0, rect.top() + 19.0),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::new(13.5, family_semibold()),
        if online || selected {
            TEXT_PRIMARY
        } else {
            TEXT_SECONDARY
        },
    );
    let sub_y = rect.top() + 40.0;
    painter.circle_filled(
        Pos2::new(rect.left() + 16.0, sub_y),
        3.5,
        if online { STATUS_GREEN } else { BORDER_STRONG },
    );
    painter.text(
        Pos2::new(rect.left() + 26.0, sub_y),
        egui::Align2::LEFT_CENTER,
        sub,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
        if online { TEXT_SECONDARY } else { TEXT_MUTED },
    );
    if let Some((percent, charging)) = battery {
        paint_battery(
            painter,
            Pos2::new(rect.right() - 12.0, sub_y),
            percent,
            charging,
        );
    }
    resp.clicked()
}

fn paint_battery(painter: &egui::Painter, right_center: Pos2, percent: u8, charging: bool) {
    let color = if charging {
        CHARGING_BLUE
    } else if percent >= 50 {
        STATUS_GREEN
    } else if percent >= 20 {
        STATUS_AMBER
    } else {
        STATUS_RED
    };
    let shell = Rect::from_min_size(
        Pos2::new(right_center.x - 25.0, right_center.y - 6.0),
        Vec2::new(22.0, 12.0),
    );
    painter.rect_stroke(
        shell,
        CornerRadius::same(3),
        Stroke::new(1.0_f32, TEXT_MUTED),
        StrokeKind::Inside,
    );
    painter.rect_filled(
        Rect::from_center_size(
            Pos2::new(shell.right() + 1.5, right_center.y),
            Vec2::new(2.0, 5.0),
        ),
        CornerRadius::same(1),
        TEXT_MUTED,
    );
    let level = shell.shrink(2.0);
    let fill_w = (level.width() * f32::from(percent.min(100)) / 100.0).max(1.5);
    painter.rect_filled(
        Rect::from_min_size(level.min, Vec2::new(fill_w, level.height())),
        CornerRadius::same(1),
        color,
    );
    painter.text(
        Pos2::new(shell.left() - 6.0, right_center.y),
        egui::Align2::RIGHT_CENTER,
        format!("{}%", percent),
        egui::FontId::new(12.5, family_semibold()),
        color,
    );
}

fn paint_brand_mark(painter: &egui::Painter, rect: Rect) {
    painter.rect_filled(rect, CONTROL_RADIUS, ACCENT_SIGNAL);
    let body = Rect::from_center_size(rect.center(), Vec2::new(13.0, 19.0));
    painter.rect_filled(body, CornerRadius::same(6), Color32::WHITE);
    painter.rect_filled(
        Rect::from_center_size(
            Pos2::new(body.center().x, body.top() + 6.0),
            Vec2::new(3.0, 5.0),
        ),
        CornerRadius::same(1),
        ACCENT_SIGNAL,
    );
}

#[derive(Clone, Copy)]
enum NavIcon {
    Sensor,
    Mouse,
    Scroll,
    Settings,
    Travel,
    Layers,
    Keys,
    Light,
    Screen,
    Curve,
}

fn paint_nav_icon(painter: &egui::Painter, icon: NavIcon, c: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let line = |x0: f32, y0: f32, x1: f32, y1: f32| {
        painter.line_segment([c + Vec2::new(x0, y0), c + Vec2::new(x1, y1)], stroke);
    };
    let frame = |w: f32, h: f32, radius: u8, offset: Vec2| {
        painter.rect_stroke(
            Rect::from_center_size(c + offset, Vec2::new(w, h)),
            CornerRadius::same(radius),
            stroke,
            StrokeKind::Middle,
        );
    };
    match icon {
        NavIcon::Sensor => {
            painter.circle_stroke(c, 5.0, stroke);
            painter.circle_filled(c, 1.5, color);
            for (x, y) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                line(x * 5.0, y * 5.0, x * 8.0, y * 8.0);
            }
        }
        NavIcon::Curve => {
            for (x0, y0, x1, y1) in [
                (-8.0, 3.0, -4.0, 3.0),
                (-4.0, 3.0, -1.0, -5.0),
                (-1.0, -5.0, 3.0, 5.0),
                (3.0, 5.0, 5.0, 0.0),
                (5.0, 0.0, 8.0, 0.0),
            ] {
                line(x0, y0, x1, y1);
            }
        }
        NavIcon::Mouse => {
            frame(11.0, 16.0, 5, Vec2::ZERO);
            line(0.0, -8.0, 0.0, -1.0);
            line(-5.5, -1.0, 5.5, -1.0);
        }
        NavIcon::Scroll => {
            frame(6.0, 8.0, 3, Vec2::ZERO);
            line(-3.0, -6.0, 0.0, -8.5);
            line(3.0, -6.0, 0.0, -8.5);
            line(-3.0, 6.0, 0.0, 8.5);
            line(3.0, 6.0, 0.0, 8.5);
        }
        NavIcon::Settings => {
            for (y, knob) in [(-5.0, 3.0), (0.0, -3.0), (5.0, 2.0)] {
                line(-8.0, y, 8.0, y);
                painter.circle_filled(c + Vec2::new(knob, y), 2.6, color);
            }
        }
        NavIcon::Travel => {
            line(-7.0, 7.5, 7.0, 7.5);
            line(0.0, -7.5, 0.0, 4.0);
            line(-4.0, 0.0, 0.0, 4.0);
            line(4.0, 0.0, 0.0, 4.0);
        }
        NavIcon::Layers => {
            frame(10.0, 10.0, 2, Vec2::new(-2.0, -2.0));
            line(-3.0, 7.0, 7.0, 7.0);
            line(7.0, 7.0, 7.0, -3.0);
        }
        NavIcon::Keys => {
            frame(18.0, 12.0, 2, Vec2::ZERO);
            for x in [-5.0, 0.0, 5.0] {
                painter.circle_filled(c + Vec2::new(x, -2.0), 1.1, color);
            }
            line(-4.0, 2.5, 4.0, 2.5);
        }
        NavIcon::Screen => {
            frame(17.0, 11.0, 2, Vec2::new(0.0, -2.0));
            line(0.0, 3.5, 0.0, 7.0);
            line(-4.5, 7.0, 4.5, 7.0);
        }
        NavIcon::Light => {
            painter.circle_stroke(c, 3.5, stroke);
            for step in 0..8 {
                let dir = Vec2::angled(step as f32 * std::f32::consts::FRAC_PI_4);
                painter.line_segment([c + dir * 5.8, c + dir * 8.0], stroke);
            }
        }
    }
}

fn quiet_button(ui: &mut egui::Ui, label: &str) -> bool {
    ui.add(
        egui::Button::new(plain_text(label, 13.0, TEXT_SECONDARY))
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .clicked()
}

fn nav_rail_item(ui: &mut egui::Ui, icon: NavIcon, label: &str, active: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let painter = ui.painter();
    if active {
        painter.rect_filled(rect, CONTROL_RADIUS, BG_CONTROL);
    } else if resp.hovered() {
        painter.rect_filled(rect, CONTROL_RADIUS, BG_PANEL);
    }
    paint_nav_icon(
        painter,
        icon,
        Pos2::new(rect.left() + 20.0, rect.center().y),
        if active { ACCENT_SIGNAL } else { TEXT_MUTED },
    );
    painter.text(
        Pos2::new(rect.left() + 40.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::new(13.5, family_semibold()),
        if active { TEXT_PRIMARY } else { TEXT_SECONDARY },
    );
    resp.clicked()
}

fn profile_rail_row_mouse(
    ui: &mut egui::Ui,
    slot_tag: &str,
    name: &str,
    sub: &str,
    selected: bool,
    enabled: bool,
    can_toggle: bool,
) -> (bool, bool) {
    let w = ui.available_width();
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
    let toggle_rect = Rect::from_center_size(
        Pos2::new(rect.right() - 16.0, rect.center().y),
        Vec2::new(30.0, 28.0),
    );
    let mut toggle_clicked = false;
    if can_toggle {
        let tr = ui
            .interact(
                toggle_rect,
                egui::Id::new(("m_prof_en", slot_tag)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if enabled {
                "Nhấn để tắt cấu hình này trên chuột"
            } else {
                "Nhấn để bật cấu hình này trên chuột"
            });
        if tr.clicked() {
            toggle_clicked = true;
        }
    }
    resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);

    let painter = ui.painter();
    painter.rect(
        rect,
        CONTROL_RADIUS,
        if selected {
            BG_CONTROL
        } else {
            Color32::TRANSPARENT
        },
        Stroke::NONE,
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        slot_tag,
        egui::FontId::new(12.0, family_semibold()),
        if selected { ACCENT_SIGNAL } else { TEXT_MUTED },
    );
    let name_x = rect.left() + 32.0;
    let sub_right = if can_toggle {
        toggle_rect.left() - 6.0
    } else {
        rect.right() - 7.0
    };
    let clipped = painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(name_x, rect.top()),
        Pos2::new((sub_right - 58.0).max(name_x + 20.0), rect.bottom()),
    ));
    clipped.text(
        Pos2::new(name_x, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::new(13.0, family_semibold()),
        if enabled { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    painter.text(
        Pos2::new(sub_right, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        sub,
        egui::FontId::new(12.0, egui::FontFamily::Proportional),
        if selected { TEXT_SECONDARY } else { TEXT_MUTED },
    );

    if can_toggle {
        let switch = Rect::from_center_size(toggle_rect.center(), Vec2::new(26.0, 14.0));
        painter.rect_filled(
            switch,
            CornerRadius::same(7),
            if enabled {
                STATUS_GREEN_LINE
            } else {
                BG_CONTROL_HOVER
            },
        );
        let knob_x = if enabled {
            switch.right() - 7.0
        } else {
            switch.left() + 7.0
        };
        painter.circle_filled(
            Pos2::new(knob_x, switch.center().y),
            5.0,
            if enabled { Color32::WHITE } else { TEXT_MUTED },
        );
    }

    (resp.clicked() && !toggle_clicked, toggle_clicked)
}

fn profile_rail_row(
    ui: &mut egui::Ui,
    slot_tag: &str,
    name: &str,
    sub: &str,
    selected: bool,
    enabled: bool,
) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    painter.rect(
        rect,
        CONTROL_RADIUS,
        if selected {
            BG_CONTROL
        } else {
            Color32::TRANSPARENT
        },
        Stroke::NONE,
        StrokeKind::Inside,
    );
    painter.text(
        Pos2::new(rect.left() + 10.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        slot_tag,
        egui::FontId::new(12.0, family_semibold()),
        if selected { ACCENT_SIGNAL } else { TEXT_MUTED },
    );
    let clipped = painter.with_clip_rect(Rect::from_min_max(
        Pos2::new(rect.left() + 32.0, rect.top()),
        Pos2::new((rect.right() - 56.0).max(rect.left() + 50.0), rect.bottom()),
    ));
    clipped.text(
        Pos2::new(rect.left() + 32.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::new(13.0, family_semibold()),
        if enabled { TEXT_PRIMARY } else { TEXT_MUTED },
    );
    painter.text(
        Pos2::new(rect.right() - 8.0, rect.center().y),
        egui::Align2::RIGHT_CENTER,
        sub,
        egui::FontId::new(12.0, egui::FontFamily::Proportional),
        if selected { TEXT_SECONDARY } else { TEXT_MUTED },
    );
    resp.clicked()
}

pub fn format_kb_key_name(matrix_idx: u8) -> &'static str {
    key_name_by_matrix(matrix_idx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mouse::profile::{crc16_ccitt, ButtonBinding, DEFAULT_SECTOR_SIZE};

    fn make_test_profile(slot: u8, wireless_rate: u8, wired_rate: u8) -> OnboardProfile {
        let mut raw = vec![0xFFu8; DEFAULT_SECTOR_SIZE];
        raw[0] = wireless_rate;
        raw[1] = wired_rate;
        raw[2] = 0;
        raw[3] = 0;
        raw[4..6].copy_from_slice(&800u16.to_le_bytes());
        raw[6..8].copy_from_slice(&800u16.to_le_bytes());
        raw[48..52].copy_from_slice(&ButtonBinding::LEFT_CLICK.to_bytes());
        let crc = crc16_ccitt(&raw[..DEFAULT_SECTOR_SIZE - 2]).to_be_bytes();
        raw[DEFAULT_SECTOR_SIZE - 2] = crc[0];
        raw[DEFAULT_SECTOR_SIZE - 1] = crc[1];
        OnboardProfile::from_bytes(slot, raw).unwrap()
    }

    fn connected_monitor() -> MonitorSnapshot {
        let mut snap = MonitorSnapshot {
            connected: true,
            ..Default::default()
        };
        snap.state.picture = snap.profiles[0];
        snap
    }

    #[test]
    fn test_monitor_slider_is_not_pulled_back_by_an_older_snapshot() {
        let mut ui = AppUiState::new();
        ui.apply_monitor_snapshot(connected_monitor());
        assert!(!ui.monitor_differs_from_profile());

        ui.mon_draft.picture.brightness = 33;
        ui.mon_edited_at = Some(Instant::now());
        ui.set_monitor_busy(true);
        ui.apply_monitor_snapshot(connected_monitor());
        ui.set_monitor_busy(false);
        assert_eq!(ui.mon_draft.picture.brightness, 33);
        assert!(ui.monitor_differs_from_profile());

        ui.mon_edited_at = Instant::now().checked_sub(MONITOR_EDIT_HOLD);
        ui.sync_monitor_draft();
        assert_eq!(ui.mon_draft, ui.mon_snap.state);
    }

    #[test]
    fn test_monitor_preset_change_shows_new_values_as_soon_as_it_finishes() {
        let mut ui = AppUiState::new();
        ui.apply_monitor_snapshot(connected_monitor());
        ui.mon_draft.picture.preset = 7;
        ui.mon_edited_at = Some(Instant::now());
        ui.monitor_command_pending = true;
        ui.set_monitor_busy(true);
        let mut next = connected_monitor();
        next.state.picture = next.profiles[1];
        next.active_profile = 1;
        ui.apply_monitor_snapshot(next.clone());
        ui.set_monitor_busy(false);
        assert_eq!(ui.mon_draft, next.state);
        assert!(!ui.busy_monitor_blocks_input());
        assert!(!ui.monitor_differs_from_profile());
    }

    #[test]
    fn test_monitor_pages_render_in_every_state() {
        let ctx = egui::Context::default();
        configure_fonts_and_style(&ctx);
        let mut ui = AppUiState::new();
        ui.active_device = ActiveDevice::Monitor;
        let mut hdr = connected_monitor();
        hdr.state.hdr = true;
        let mut srgb = connected_monitor();
        srgb.state.picture.preset = 3;
        for snap in [MonitorSnapshot::default(), connected_monitor(), hdr, srgb] {
            ui.apply_monitor_snapshot(snap);
            for tab in [MonitorTab::Picture, MonitorTab::Gaming, MonitorTab::System] {
                ui.monitor_tab = tab;
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    ui.render(ctx);
                });
                assert!(!output.shapes.is_empty());
            }
        }
    }

    fn connected_dac() -> DacSnapshot {
        DacSnapshot {
            connected: true,
            ..Default::default()
        }
    }

    #[test]
    fn test_eq_edit_is_kept_while_busy_and_replaced_after_a_profile_change() {
        let mut ui = AppUiState::new();
        ui.apply_dac_snapshot(connected_dac());
        assert!(!ui.dac_differs_from_profile());
        ui.dac_draft.bank.bands[3].set_gain_db(4.0);
        ui.dac_edited_at = Some(Instant::now());
        ui.set_dac_busy(true);
        ui.apply_dac_snapshot(connected_dac());
        ui.set_dac_busy(false);
        assert!(ui.dac_differs_from_profile());

        ui.dac_command_pending = true;
        ui.set_dac_busy(true);
        let mut next = connected_dac();
        next.tuning = next.profiles[1].tuning;
        next.active_profile = 1;
        ui.apply_dac_snapshot(next.clone());
        ui.set_dac_busy(false);
        assert_eq!(ui.dac_draft, next.tuning);
        assert!(!ui.dac_differs_from_profile());
    }

    #[test]
    fn test_audio_pages_render_and_send_nothing_on_their_own() {
        let ctx = egui::Context::default();
        configure_fonts_and_style(&ctx);
        let mut ui = AppUiState::new();
        ui.active_device = ActiveDevice::Audio;
        let mut valorant = connected_dac();
        valorant.tuning = valorant.profiles[1].tuning;
        let mut own = connected_dac();
        own.tuning.set_preamp_db(-4);
        own.options = Some(DacOptions {
            filter: 0,
            class_ab: true,
            high_gain: false,
            balance: -3,
        });
        own.active_profile = 2;
        let mut profile = own.profiles[0].clone();
        profile.name = "Nghe nhạc".into();
        own.profiles.push(profile);
        for snap in [DacSnapshot::default(), connected_dac(), valorant, own] {
            ui.apply_dac_snapshot(snap);
            for tab in [AudioTab::Eq, AudioTab::Dac] {
                ui.audio_tab = tab;
                let output = ctx.run(egui::RawInput::default(), |ctx| {
                    assert!(ui.render(ctx).is_empty());
                });
                assert!(!output.shapes.is_empty());
            }
        }
    }

    #[test]
    fn test_the_name_field_clears_only_once_the_profile_exists() {
        let mut ui = AppUiState::new();
        ui.dac_name_input = " Nhạc ".into();
        ui.apply_dac_snapshot(connected_dac());
        assert_eq!(ui.dac_name_input, " Nhạc ");
        let mut created = connected_dac();
        let mut profile = created.profiles[0].clone();
        profile.name = "Nhạc".into();
        created.profiles.push(profile);
        created.active_profile = 2;
        ui.apply_dac_snapshot(created);
        assert!(ui.dac_name_input.is_empty());
    }

    #[test]
    fn test_apply_mouse_snapshot_force_sync_preserves_dirty_draft() {
        let mut ui = AppUiState::new();
        let prof1 = make_test_profile(1, 5, 3);
        let snap = DeviceSnapshot {
            connected: true,
            is_wired: true,
            active_profile_slot: 1,
            directory: Some(ProfileDirectory {
                raw: vec![0xFF; DEFAULT_SECTOR_SIZE],
                enabled: [true, false, false, false, false],
            }),
            profiles: vec![prof1],
            ..Default::default()
        };

        ui.apply_mouse_snapshot(snap.clone());
        assert!(!ui.mouse_has_unsaved_changes());

        ui.draft_profiles[0].stages[0].dpi_x = 1600;
        assert!(ui.mouse_has_unsaved_changes());
        ui.apply_mouse_snapshot(snap.clone());
        assert_eq!(ui.draft_profiles[0].stages[0].dpi_x, 1600);

        ui.force_sync_next_mouse_snapshot = true;
        ui.apply_mouse_snapshot(snap);
        assert!(!ui.force_sync_next_mouse_snapshot);
        assert_eq!(ui.draft_profiles[0].stages[0].dpi_x, 800);
    }

    #[test]
    fn test_confirm_close_asks_once_when_changes_are_unsaved() {
        let mut ui = AppUiState::new();
        assert!(ui.confirm_close());

        ui.kb_snap.connected = true;
        ui.kb_draft_func.tachyon_mode = !ui.kb_draft_func.tachyon_mode;
        assert!(!ui.confirm_close());
        assert!(ui.toast.is_some());
        assert!(ui.confirm_close());

        ui.confirm_discard_since = None;
        ui.discard_kb_draft();
        assert!(ui.confirm_close());
    }

    #[test]
    fn test_tray_rate_change_keeps_unsaved_dpi_edit() {
        let mut ui = AppUiState::new();
        let snap = |rate| DeviceSnapshot {
            connected: true,
            profiles: vec![make_test_profile(1, rate, 3)],
            ..Default::default()
        };
        ui.apply_mouse_snapshot(snap(5));
        ui.draft_profiles[0].stages[0].dpi_x = 1600;

        ui.apply_mouse_snapshot(snap(6));

        assert_eq!(ui.draft_profiles[0].stages[0].dpi_x, 1600);
        assert_eq!(ui.draft_profiles[0].wireless_rate_idx, 6);
        assert!(ui.mouse_has_unsaved_changes());
    }

    #[test]
    fn test_flush_pending_config_save_flag() {
        let mut ui = AppUiState::new();
        assert!(!ui.flush_pending_config_save());
        ui.config_dirty_since = Some(Instant::now());
        assert!(ui.flush_pending_config_save());
        assert!(!ui.flush_pending_config_save());
    }

    #[test]
    fn test_mouse_dirty_detects_default_shift_and_sleep_timers() {
        let mut ui = AppUiState::new();
        let prof1 = make_test_profile(1, 5, 3);
        let snap = DeviceSnapshot {
            connected: true,
            active_profile_slot: 1,
            directory: Some(ProfileDirectory {
                raw: vec![0xFF; DEFAULT_SECTOR_SIZE],
                enabled: [true, false, false, false, false],
            }),
            profiles: vec![prof1],
            ..Default::default()
        };
        ui.apply_mouse_snapshot(snap);
        assert!(!ui.mouse_has_unsaved_changes());

        ui.draft_profiles[0].default_dpi_idx = 2;
        assert!(ui.mouse_has_unsaved_changes());
        ui.draft_profiles[0].default_dpi_idx = 0;
        assert!(!ui.mouse_has_unsaved_changes());

        ui.draft_profiles[0].shift_dpi_idx = 1;
        assert!(ui.mouse_has_unsaved_changes());
        ui.draft_profiles[0].shift_dpi_idx = 0;

        ui.draft_profiles[0].power_save_sec = 120;
        assert!(ui.mouse_has_unsaved_changes());
        ui.draft_profiles[0].power_save_sec = 60;

        ui.draft_profiles[0].power_off_sec = 600;
        assert!(ui.mouse_has_unsaved_changes());
    }

    #[test]
    fn test_kb_save_rate_diff_and_pending_debug_toggle() {
        let mut ui = AppUiState::new();
        let mut ksnap = KeyboardSnapshot {
            connected: true,
            debug_mode_active: false,
            ..Default::default()
        };
        ksnap.func.polling_rate_code = 1;
        ui.apply_keyboard_snapshot(ksnap.clone());

        // Pending live-travel ON must not be flipped back by an in-flight snapshot with debug=false
        ui.kb_live_travel_enabled = true;
        ui.kb_pending_debug_toggle = Some((true, Instant::now()));
        ui.apply_keyboard_snapshot(ksnap.clone());
        assert!(ui.kb_live_travel_enabled);

        // Once matching debug=true arrives, pending flag clears cleanly
        let mut ack = ksnap.clone();
        ack.debug_mode_active = true;
        ui.apply_keyboard_snapshot(ack);
        assert!(ui.kb_live_travel_enabled);
        assert!(ui.kb_pending_debug_toggle.is_none());

        ui.kb_live_travel_enabled = true;
        ui.kb_pending_debug_toggle = Some((true, Instant::now()));
        let disconnected = KeyboardSnapshot {
            connected: false,
            debug_mode_active: false,
            ..Default::default()
        };
        ui.apply_keyboard_snapshot(disconnected);
        assert!(!ui.kb_live_travel_enabled);
        assert!(ui.kb_pending_debug_toggle.is_none());

        ui.force_sync_next_mouse_snapshot = true;
        ui.set_mouse_busy(false);
        assert!(!ui.force_sync_next_mouse_snapshot);
        ui.force_sync_next_kb_snapshot = true;
        ui.set_kb_busy(false);
        assert!(!ui.force_sync_next_kb_snapshot);

        // Changing polling rate automatically sets update_report_rate = true
        ui.kb_draft_func.polling_rate_code = 2;
        let cmds = ui.collect_kb_save_commands();
        assert_eq!(cmds.len(), 1);
        match &cmds[0] {
            KbCommand::SaveFunc {
                update_report_rate, ..
            } => assert!(*update_report_rate),
            other => panic!("Unexpected cmd: {:?}", other),
        }

        // Changing only lock_win keeps update_report_rate = false
        ui.kb_draft_func.polling_rate_code = 1;
        ui.kb_draft_func.lock_win = true;
        let cmds2 = ui.collect_kb_save_commands();
        match &cmds2[0] {
            KbCommand::SaveFunc {
                update_report_rate, ..
            } => assert!(!*update_report_rate),
            other => panic!("Unexpected cmd: {:?}", other),
        }
    }

    #[test]
    fn test_rate_change_is_saved_after_every_other_keyboard_edit() {
        let mut ui = AppUiState::new();
        ui.kb_draft_func.polling_rate_code = ui.kb_snap.func.polling_rate_code % 4 + 1;
        ui.kb_draft_colors[0] = [1, 2, 3];
        ui.kb_draft_triggers[0].actuation_raw += 10;
        ui.kb_draft_layers[1][0] = [16, 0, 4];
        ui.kb_draft_macros[0].play_mode = 255;

        let cmds = ui.collect_kb_save_commands();

        assert_eq!(cmds.len(), 5);
        assert!(matches!(
            cmds.last(),
            Some(KbCommand::SaveFunc {
                update_report_rate: true,
                ..
            })
        ));
    }

    #[test]
    fn test_apply_config_dirty_guard_and_discard_drafts() {
        let mut ui = AppUiState::new();
        ui.config.profile_names[0] = "Custom Typing".into();
        ui.mark_config_dirty();

        let mut stale_cfg = AppConfig::default();
        stale_cfg.profile_names[0] = "Old Name".into();
        ui.apply_config(stale_cfg.clone());
        assert_eq!(ui.config.profile_names[0], "Custom Typing");

        assert!(ui.flush_pending_config_save());
        ui.apply_config(stale_cfg);
        assert_eq!(ui.config.profile_names[0], "Old Name");

        let prof1 = make_test_profile(1, 5, 3);
        let msnap = DeviceSnapshot {
            connected: true,
            active_profile_slot: 1,
            active_dpi_idx: 0,
            directory: Some(ProfileDirectory {
                raw: vec![0xFF; DEFAULT_SECTOR_SIZE],
                enabled: [true, false, false, false, false],
            }),
            profiles: vec![prof1],
            ..Default::default()
        };
        ui.apply_mouse_snapshot(msnap);
        ui.draft_profiles[0].stages[0].dpi_x = 3200;
        assert!(ui.mouse_has_unsaved_changes());
        ui.discard_mouse_draft();
        assert!(!ui.mouse_has_unsaved_changes());
        assert_eq!(ui.draft_profiles[0].stages[0].dpi_x, 800);

        let ksnap = KeyboardSnapshot {
            connected: true,
            ..Default::default()
        };
        ui.apply_keyboard_snapshot(ksnap);
        ui.kb_draft_func.lock_win = true;
        ui.kb_draft_colors[0] = [10, 20, 30];
        assert!(ui.kb_has_unsaved_changes());
        ui.discard_kb_draft();
        assert!(!ui.kb_has_unsaved_changes());
        assert!(!ui.kb_draft_func.lock_win);
        assert_eq!(ui.kb_draft_colors[0], ui.kb_snap.per_key_rgb[0]);
    }

    #[test]
    fn test_apply_mouse_snapshot_syncs_after_compacted_save_but_keeps_draft_on_battery_poll() {
        let mut ui = AppUiState::new();
        let mut prof1 = make_test_profile(1, 5, 3);
        prof1.stages[1].enabled = false;
        let base_snap = DeviceSnapshot {
            connected: true,
            active_profile_slot: 1,
            active_dpi_idx: 0,
            directory: Some(ProfileDirectory {
                raw: vec![0xFF; DEFAULT_SECTOR_SIZE],
                enabled: [true, false, false, false, false],
            }),
            profiles: vec![prof1],
            ..Default::default()
        };
        ui.apply_mouse_snapshot(base_snap.clone());

        ui.draft_profiles[0].stages[2].dpi_x = 1800;
        assert!(ui.mouse_has_unsaved_changes());

        let mut battery_poll_snap = base_snap.clone();
        battery_poll_snap.is_sleeping = true;
        ui.apply_mouse_snapshot(battery_poll_snap);
        assert_eq!(ui.draft_profiles[0].stages[2].dpi_x, 1800);
        assert!(ui.mouse_has_unsaved_changes());

        let mut saved_prof = make_test_profile(1, 5, 3);
        saved_prof.stages[1].dpi_x = 1800;
        saved_prof.stages[1].dpi_y = 1800;
        let saved_snap = DeviceSnapshot {
            profiles: vec![saved_prof],
            ..base_snap
        };
        ui.force_sync_next_mouse_snapshot = true;
        ui.apply_mouse_snapshot(saved_snap);
        assert!(!ui.mouse_has_unsaved_changes());
        assert_eq!(ui.draft_profiles[0].stages[1].dpi_x, 1800);
    }
}
