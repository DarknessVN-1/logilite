use crate::config::{self, AppConfig, Language};
use crate::device::{BatteryInfo, DeviceSnapshot, HwCommand, SUPPORTED_WRITE_PROFILE_FORMAT};
use crate::profile::{
    dpi_step_at, report_rate_hz, report_rate_latency_label, snap_dpi, ButtonBinding, DpiRange,
    LightforceMode, Lod, OnboardProfile, ProfileDirectory, SpecialAction, SurfaceMode,
    HID_KEY_CHOICES, REPORT_RATES_HZ,
};
use crate::tray::{TrayProfileItem, TrayViewState};
use crate::win32;
use egui::{
    Align, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Layout,
    Margin, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

// =============================================================================
// Obsidian Precision Hardware Studio Palette (Synced with Figma "LogiLite Tokens")
// =============================================================================
const BG_CANVAS: Color32 = Color32::from_rgb(10, 10, 12); // #0A0A0C
const BG_RAIL: Color32 = Color32::from_rgb(17, 17, 20); // #111114
const BG_SURFACE: Color32 = Color32::from_rgb(22, 22, 26); // #16161A
const BG_CONTROL: Color32 = Color32::from_rgb(30, 30, 36); // #1E1E24
const BG_RECESSED: Color32 = Color32::from_rgb(14, 14, 18); // #0E0E12
const BORDER_SUBTLE: Color32 = Color32::from_rgb(36, 36, 43); // #24242B
const BORDER_STRONG: Color32 = Color32::from_rgb(52, 52, 63); // #34343F
const TEXT_PRIMARY: Color32 = Color32::from_rgb(250, 250, 250); // #FAFAFA
const TEXT_SECONDARY: Color32 = Color32::from_rgb(161, 161, 170); // #A1A1AA
const TEXT_MUTED: Color32 = Color32::from_rgb(113, 113, 122); // #71717A
const TEXT_ON_WHITE: Color32 = Color32::from_rgb(10, 10, 12); // #0A0A0C
const ACCENT_WHITE: Color32 = Color32::from_rgb(244, 244, 246); // #F4F4F6
const ACCENT_BLUE: Color32 = Color32::from_rgb(59, 130, 246); // #3B82F6
const ACCENT_BLUE_DIM: Color32 = Color32::from_rgb(23, 37, 66); // #172542
const STATUS_GREEN: Color32 = Color32::from_rgb(34, 197, 94); // #22C55E
const STATUS_GREEN_DIM: Color32 = Color32::from_rgb(17, 41, 27); // #11291B
const STATUS_AMBER: Color32 = Color32::from_rgb(245, 158, 11); // #F59E0B
const STATUS_AMBER_DIM: Color32 = Color32::from_rgb(46, 34, 13); // #2E220D
const STATUS_RED: Color32 = Color32::from_rgb(239, 68, 68); // #EF4444
const STATUS_RED_DIM: Color32 = Color32::from_rgb(50, 18, 22); // #321216

const STAGE_DOTS: [Color32; 5] = [
    Color32::from_rgb(59, 130, 246),  // Blue
    Color32::from_rgb(34, 197, 94),   // Green
    Color32::from_rgb(245, 158, 11),  // Amber
    Color32::from_rgb(168, 85, 247),  // Purple
    Color32::from_rgb(244, 114, 182), // Rose
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    DpiSensor,
    Buttons,
    Scroll,
    DeviceSystem,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonActionCategory {
    Mouse,
    DpiProfile,
    Media,
    Keyboard,
}

#[derive(Debug, Clone)]
pub enum UiOutputAction {
    Hw(HwCommand),
    HideToTray,
    QuitApp,
    SyncTray,
}

pub struct AppUiState {
    pub config: AppConfig,
    pub snapshot: DeviceSnapshot,
    pub draft_dir: Option<ProfileDirectory>,
    pub draft_profiles: Vec<OnboardProfile>,
    pub selected_slot: u8,
    pub selected_stage: usize,
    pub selected_button: usize,
    pub action_cat: ButtonActionCategory,
    pub active_tab: ActiveTab,
    pub busy: bool,
    pub autostart_enabled: bool,
    pub win_scroll_lines: u32,
    pub last_battery_sync: Option<Instant>,
    pub toast: Option<(bool, String, Instant)>,
    pub confirm_restore_factory: Option<Instant>,
    pub force_sync_next_snapshot: bool,
    config_dirty_since: Option<Instant>,
}

impl Default for AppUiState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppUiState {
    pub fn new() -> Self {
        let config = config::load_config();
        let snapshot = DeviceSnapshot::default_for_lang(config.language);
        Self {
            config,
            snapshot,
            draft_dir: None,
            draft_profiles: Vec::new(),
            selected_slot: 1,
            selected_stage: 0,
            selected_button: 3, // Default focus M4
            action_cat: ButtonActionCategory::Mouse,
            active_tab: ActiveTab::DpiSensor,
            busy: false,
            autostart_enabled: win32::is_autostart_enabled(),
            win_scroll_lines: win32::get_windows_scroll_lines(),
            last_battery_sync: None,
            toast: None,
            confirm_restore_factory: None,
            force_sync_next_snapshot: false,
            config_dirty_since: None,
        }
    }

    pub fn flush_pending_config_save(&mut self) -> bool {
        if self.config_dirty_since.take().is_some() {
            let _ = config::save_config(&self.config);
            true
        } else {
            false
        }
    }

    pub fn select_slot(&mut self, slot: u8) {
        let s = slot.clamp(1, 5);
        self.selected_slot = s;
        if let Some(p) = self.draft_profiles.iter().find(|p| p.slot == s) {
            self.selected_stage = (p.default_dpi_idx as usize).min(4);
        }
    }

    pub fn apply_snapshot(&mut self, snap: DeviceSnapshot) {
        let had_profiles = !self.draft_profiles.is_empty();
        let prev_hw_slot = self.snapshot.active_profile_slot;
        let dirty = self.has_unsaved_changes();
        let force_sync = self.force_sync_next_snapshot;
        if !snap.profiles.is_empty() {
            self.force_sync_next_snapshot = false;
        }
        if snap.battery.is_some() && !snap.is_sleeping {
            self.last_battery_sync = Some(Instant::now());
        }
        self.snapshot = snap.clone();
        if !had_profiles || !dirty || force_sync {
            self.draft_dir = snap.directory.clone();
            self.draft_profiles = snap.profiles.clone();
            let hw_slot_changed = had_profiles && snap.active_profile_slot != prev_hw_slot;
            if hw_slot_changed
                || !self
                    .draft_profiles
                    .iter()
                    .any(|p| p.slot == self.selected_slot)
            {
                self.selected_slot = snap.active_profile_slot.clamp(1, 5);
            }
            if let Some(p) = self
                .draft_profiles
                .iter()
                .find(|p| p.slot == self.selected_slot)
            {
                let preferred = if self.selected_slot == snap.active_profile_slot {
                    snap.active_dpi_idx as usize
                } else {
                    p.default_dpi_idx as usize
                };
                self.selected_stage = preferred.min(4);
            }
        }
    }

    pub fn apply_battery_update(
        &mut self,
        battery: Option<BatteryInfo>,
        is_sleeping: bool,
        is_wired: bool,
        connected: bool,
    ) {
        self.snapshot.battery = battery;
        self.snapshot.is_sleeping = is_sleeping;
        self.snapshot.is_wired = is_wired;
        self.snapshot.connected = connected;
        if battery.is_some() && !is_sleeping {
            self.last_battery_sync = Some(Instant::now());
        }
    }

    pub fn set_toast(&mut self, is_error: bool, message: String) {
        self.toast = Some((is_error, message, Instant::now()));
    }

    pub fn set_language(&mut self, lang: Language, actions: &mut Vec<UiOutputAction>) {
        if self.config.language == lang {
            return;
        }
        self.config.language = lang;
        let _ = config::save_config(&self.config);
        actions.push(UiOutputAction::Hw(HwCommand::SetLanguage(lang)));
        actions.push(UiOutputAction::SyncTray);
        self.set_toast(
            false,
            lang.pick(
                "Đã chuyển ngôn ngữ sang Tiếng Việt",
                "Switched interface language to English",
            )
            .into(),
        );
    }

    pub fn has_unsaved_changes(&self) -> bool {
        if self.draft_profiles.is_empty() || self.snapshot.profiles.is_empty() {
            return false;
        }
        if self.draft_dir != self.snapshot.directory {
            return true;
        }
        self.draft_profiles != self.snapshot.profiles
    }

    pub fn build_tray_state(&self) -> TrayViewState {
        let mut items = Vec::new();
        let dir_enabled = self
            .snapshot
            .directory
            .as_ref()
            .map(|d| d.enabled)
            .unwrap_or([true, false, false, false, false]);

        for p in &self.snapshot.profiles {
            let idx = (p.slot as usize).saturating_sub(1).min(4);
            let rate_idx = if self.snapshot.is_wired {
                p.wired_rate_idx
            } else {
                p.wireless_rate_idx
            };
            items.push(TrayProfileItem {
                slot: p.slot,
                name: self.config.profile_names[idx].clone(),
                enabled: dir_enabled[idx],
                dpi: p.active_default_dpi(),
                rate_hz: report_rate_hz(rate_idx),
            });
        }

        let active_prof = self
            .snapshot
            .profiles
            .iter()
            .find(|p| p.slot == self.snapshot.active_profile_slot);

        let active_dpi = active_prof
            .map(|p| {
                let st_i = (self.snapshot.active_dpi_idx as usize).min(4);
                if p.stages[st_i].enabled {
                    p.stages[st_i].dpi_x
                } else {
                    p.active_default_dpi()
                }
            })
            .unwrap_or(800);

        let active_rate_idx = active_prof
            .map(|p| {
                if self.snapshot.is_wired {
                    p.wired_rate_idx
                } else {
                    p.wireless_rate_idx
                }
            })
            .unwrap_or(self.snapshot.live_report_rate_idx);

        let supported_rate_mask = if self.snapshot.is_wired {
            self.snapshot.supported_wired_rate_mask
        } else {
            self.snapshot.supported_wireless_rate_mask
        };

        let lang = self.config.language;
        TrayViewState {
            language: lang,
            model_name: if self.snapshot.connected || !self.snapshot.raw_name.is_empty() {
                self.snapshot.display_name.clone()
            } else {
                "LogiLite".into()
            },
            connected: self.snapshot.connected,
            is_sleeping: self.snapshot.is_sleeping,
            battery_pct: self.snapshot.battery.map(|b| b.percent),
            charging: self
                .snapshot
                .battery
                .map(|b| b.charging.is_charging())
                .unwrap_or(false),
            charging_label: self
                .snapshot
                .battery
                .map(|b| b.charging.label(lang).to_string())
                .unwrap_or_else(|| lang.pick("Chưa rõ", "Unknown").into()),
            active_slot: self.snapshot.active_profile_slot,
            active_dpi,
            active_rate_idx,
            supported_rate_mask,
            surface_mode: self.snapshot.surface_mode,
            lightforce_mode: self.snapshot.lightforce_mode,
            profiles: items,
        }
    }

    pub fn render(&mut self, ctx: &egui::Context) -> Vec<UiOutputAction> {
        let mut actions = Vec::new();

        if let Some((_, _, at)) = &self.toast {
            let ttl = Duration::from_secs(6);
            let elapsed = at.elapsed();
            if elapsed >= ttl {
                self.toast = None;
            } else {
                ctx.request_repaint_after(ttl - elapsed);
            }
        }

        if let Some(at) = self.confirm_restore_factory {
            let ttl = Duration::from_secs(5);
            let elapsed = at.elapsed();
            if elapsed >= ttl {
                self.confirm_restore_factory = None;
            } else {
                ctx.request_repaint_after(ttl - elapsed);
            }
        }

        if let Some(dirty_at) = self.config_dirty_since {
            let debounce = Duration::from_millis(400);
            let elapsed = dirty_at.elapsed();
            if elapsed >= debounce {
                if self.flush_pending_config_save() {
                    actions.push(UiOutputAction::SyncTray);
                }
            } else {
                ctx.request_repaint_after(debounce - elapsed);
            }
        }

        let is_dirty = self.has_unsaved_changes();

        // Left Navigation Rail (224px)
        egui::SidePanel::left("obsidian_nav_rail")
            .exact_width(224.0)
            .resizable(false)
            .frame(
                Frame::new()
                    .fill(BG_RAIL)
                    .inner_margin(Margin::symmetric(14, 16))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_nav_rail(ui, is_dirty, &mut actions);
            });

        // Bottom subtle status bar (34px)
        egui::TopBottomPanel::bottom("obsidian_footer")
            .frame(
                Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(20, 7))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_footer(ui, is_dirty, &mut actions);
            });

        // Top Bar (56px)
        egui::TopBottomPanel::top("obsidian_top_bar")
            .frame(
                Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(24, 11))
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui, is_dirty, &mut actions);
            });

        // Main Workspace Canvas
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(BG_CANVAS)
                    .inner_margin(Margin::symmetric(24, 20)),
            )
            .show(ctx, |ui| {
                self.render_main_view(ui, is_dirty, &mut actions);
            });

        actions
    }

    // =========================================================================
    // LEFT NAVIGATION RAIL (Brand, Battery Telemetry, 4 Views, 5 Onboard Slots)
    // =========================================================================
    fn render_nav_rail(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let lang = self.config.language;

        // Brand, Language Quick-Toggle & Mouse Model
        let mut next_lang: Option<Language> = None;
        ui.horizontal(|ui| {
            let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
            ui.painter().circle_filled(dot_r.center(), 4.0, ACCENT_BLUE);
            ui.label(sb_text("LOGILITE", 14.0, TEXT_PRIMARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut lang_idx = match lang {
                    Language::Vi => 0,
                    Language::En => 1,
                };
                if segmented_control_compact(ui, &["VI", "EN"], &mut lang_idx, 30.0) {
                    next_lang = Some(if lang_idx == 1 {
                        Language::En
                    } else {
                        Language::Vi
                    });
                }
            });
        });
        if let Some(nl) = next_lang {
            self.set_language(nl, actions);
        }
        let short_model = if self.snapshot.raw_name.trim().is_empty() {
            if self.snapshot.is_sleeping {
                lang.pick("Chuột đang ngủ", "Mouse sleeping").to_string()
            } else {
                lang.pick("Chưa kết nối thiết bị", "No device connected")
                    .to_string()
            }
        } else {
            self.snapshot
                .display_name
                .strip_prefix("Logitech G ")
                .or_else(|| self.snapshot.display_name.strip_prefix("Logitech "))
                .unwrap_or(&self.snapshot.display_name)
                .to_string()
        };
        ui.label(RichText::new(short_model).size(11.0).color(TEXT_MUTED));
        ui.add_space(12.0);

        // Battery Telemetry Card (clickable for instant battery sync)
        let bat_card = Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (st_dot, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    let dot_col = if !self.snapshot.connected {
                        STATUS_RED
                    } else if self.snapshot.is_sleeping {
                        STATUS_AMBER
                    } else if self
                        .snapshot
                        .battery
                        .is_some_and(|b| b.charging.is_charging())
                    {
                        ACCENT_BLUE
                    } else {
                        STATUS_GREEN
                    };
                    ui.painter().circle_filled(st_dot.center(), 3.0, dot_col);

                    let conn_lbl = if !self.snapshot.connected {
                        "OFFLINE"
                    } else if self.snapshot.is_wired {
                        "USB-C"
                    } else if self.snapshot.is_sleeping {
                        lang.pick("ĐANG NGỦ", "SLEEPING")
                    } else {
                        "LIGHTSPEED"
                    };
                    ui.label(sb_text(conn_lbl, 11.0, TEXT_SECONDARY));

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (pct_str, pct_col) = match self.snapshot.battery {
                            Some(b) if b.charging.is_charging() => (
                                format!("{}% {}", b.percent, lang.pick("Sạc", "Chg")),
                                ACCENT_BLUE,
                            ),
                            Some(b) if b.percent >= 50 => (format!("{}%", b.percent), STATUS_GREEN),
                            Some(b) if b.percent >= 20 => (format!("{}%", b.percent), STATUS_AMBER),
                            Some(b) => (format!("{}%", b.percent), STATUS_RED),
                            None => ("--".into(), TEXT_MUTED),
                        };
                        ui.label(
                            RichText::new(pct_str)
                                .monospace()
                                .strong()
                                .size(12.0)
                                .color(pct_col),
                        );
                    });
                });

                ui.add_space(7.0);
                // 4px clean progress track
                let (track_rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                ui.painter()
                    .rect_filled(track_rect, CornerRadius::same(2), BG_RECESSED);
                if let Some(b) = self.snapshot.battery {
                    let frac = (b.percent as f32 / 100.0).clamp(0.03, 1.0);
                    let fill_col = if b.charging.is_charging() {
                        ACCENT_BLUE
                    } else if b.percent >= 50 {
                        STATUS_GREEN
                    } else if b.percent >= 20 {
                        STATUS_AMBER
                    } else {
                        STATUS_RED
                    };
                    let fill_rect = Rect::from_min_size(
                        track_rect.min,
                        Vec2::new(track_rect.width() * frac, 4.0),
                    );
                    ui.painter()
                        .rect_filled(fill_rect, CornerRadius::same(2), fill_col);
                }
            });

        let bat_tip = match (self.snapshot.battery, self.last_battery_sync) {
            (Some(b), Some(t)) => format!(
                "{}\n{}",
                if lang == Language::En {
                    format!(
                        "{} • Updated {}s ago",
                        b.charging.label(lang),
                        t.elapsed().as_secs()
                    )
                } else {
                    format!(
                        "{} • Cập nhật {} giây trước",
                        b.charging.label(lang),
                        t.elapsed().as_secs()
                    )
                },
                lang.pick(
                    "Nhấn để cập nhật trạng thái pin ngay",
                    "Click to refresh battery status now",
                )
            ),
            (Some(b), None) => format!(
                "{}\n{}",
                b.charging.label(lang),
                lang.pick(
                    "Nhấn để cập nhật trạng thái pin ngay",
                    "Click to refresh battery status now",
                )
            ),
            _ => lang
                .pick(
                    "Nhấn để kiểm tra kết nối và cập nhật pin ngay",
                    "Click to check connection and refresh battery now",
                )
                .into(),
        };
        if bat_card
            .response
            .interact(Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(bat_tip)
            .clicked()
            && !self.busy
        {
            actions.push(UiOutputAction::Hw(HwCommand::PollBattery));
        }

        ui.add_space(14.0);

        // 4 Navigation Items
        let nav_items = [
            (
                ActiveTab::DpiSensor,
                lang.pick("Cảm biến & DPI", "Sensor & DPI"),
            ),
            (ActiveTab::Buttons, lang.pick("Phím bấm", "Buttons")),
            (ActiveTab::Scroll, lang.pick("Con lăn", "Scroll")),
            (
                ActiveTab::DeviceSystem,
                lang.pick("Thiết bị & Hệ thống", "Device & System"),
            ),
        ];
        for (tab, label) in nav_items {
            let is_act = self.active_tab == tab;
            let row_resp = Frame::new()
                .fill(if is_act {
                    BG_CONTROL
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if is_act {
                    Stroke::new(1.0_f32, BORDER_STRONG)
                } else {
                    Stroke::NONE
                })
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (d, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                        ui.painter().circle_filled(
                            d.center(),
                            3.5,
                            if is_act { ACCENT_BLUE } else { TEXT_MUTED },
                        );
                        ui.add_space(4.0);
                        ui.label(if is_act {
                            sb_text(label, 13.0, TEXT_PRIMARY)
                        } else {
                            RichText::new(label).size(13.0).color(TEXT_SECONDARY)
                        });
                    });
                });
            if row_resp
                .response
                .interact(Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.active_tab = tab;
            }
            ui.add_space(3.0);
        }

        // Bottom Onboard Slots Switcher
        let remaining_h = (ui.available_height() - 220.0).max(12.0);
        ui.add_space(remaining_h);

        ui.horizontal(|ui| {
            ui.label(sb_text(
                lang.pick("BỘ NHỚ CHUỘT", "ONBOARD MEMORY"),
                10.5,
                TEXT_MUTED,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let oob_lbl = if self.snapshot.onboard_mode {
                    lang.pick("TRONG CHUỘT", "ONBOARD")
                } else {
                    lang.pick("PHẦN MỀM", "SOFTWARE")
                };
                ui.label(RichText::new(oob_lbl).monospace().size(10.0).color(
                    if self.snapshot.onboard_mode {
                        STATUS_GREEN
                    } else {
                        STATUS_AMBER
                    },
                ));
            });
        });
        ui.add_space(6.0);

        if self.draft_profiles.is_empty() {
            ui.label(
                RichText::new(lang.pick(
                    "Đang đọc 5 slot từ chuột...",
                    "Reading 5 slots from mouse...",
                ))
                .size(11.5)
                .color(TEXT_MUTED),
            );
        } else {
            for i in 0..self.draft_profiles.len() {
                let slot = self.draft_profiles[i].slot;
                let slot_idx = (slot as usize).saturating_sub(1).min(4);
                let is_sel = self.selected_slot == slot;
                let is_hw = self.snapshot.active_profile_slot == slot;
                let enabled = self
                    .draft_dir
                    .as_ref()
                    .map(|d| d.enabled[slot_idx])
                    .unwrap_or(slot == 1);

                let mut checkbox_clicked = false;
                let resp = Frame::new()
                    .fill(if is_sel {
                        BG_SURFACE
                    } else {
                        Color32::TRANSPARENT
                    })
                    .stroke(if is_sel {
                        Stroke::new(1.0_f32, BORDER_STRONG)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::symmetric(8, 6))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("P{}", slot))
                                    .monospace()
                                    .strong()
                                    .size(11.0)
                                    .color(if is_hw {
                                        STATUS_GREEN
                                    } else if is_sel {
                                        ACCENT_BLUE
                                    } else {
                                        TEXT_MUTED
                                    }),
                            );
                            let name = &self.config.profile_names[slot_idx];
                            ui.add(
                                egui::Label::new(if is_sel {
                                    sb_text(name, 12.0, TEXT_PRIMARY)
                                } else {
                                    RichText::new(name).size(12.0).color(if enabled {
                                        TEXT_SECONDARY
                                    } else {
                                        TEXT_MUTED
                                    })
                                })
                                .truncate(),
                            );

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if slot > 1 {
                                    if let Some(dir) = self.draft_dir.as_mut() {
                                        let mut en = dir.enabled[slot_idx];
                                        let cb = ui.checkbox(&mut en, "").on_hover_text(lang.pick(
                                            "Bật / Tắt chế độ này trên chuột",
                                            "Enable / Disable this slot on mouse",
                                        ));
                                        if cb.clicked() || cb.changed() {
                                            checkbox_clicked = true;
                                        }
                                        if cb.changed() {
                                            dir.enabled[slot_idx] = en;
                                        }
                                    }
                                }
                                let p = &self.draft_profiles[i];
                                let meta = if enabled {
                                    let r_idx = if self.snapshot.is_wired {
                                        p.wired_rate_idx
                                    } else {
                                        p.wireless_rate_idx
                                    };
                                    let hz = report_rate_hz(r_idx);
                                    let hz_s = if hz >= 1000 {
                                        format!("{}K", hz / 1000)
                                    } else {
                                        format!("{}", hz)
                                    };
                                    format!("{}•{}", p.active_default_dpi(), hz_s)
                                } else {
                                    lang.pick("Tắt", "Off").into()
                                };
                                ui.label(
                                    RichText::new(meta).monospace().size(10.5).color(TEXT_MUTED),
                                );
                            });
                        });
                    });

                if !checkbox_clicked
                    && resp
                        .response
                        .interact(Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                {
                    self.selected_slot = slot;
                    self.selected_stage = (self.draft_profiles[i].default_dpi_idx as usize).min(4);
                    // Also trigger hardware profile switch if slot is enabled and not active
                    if enabled && !is_hw && !is_dirty {
                        actions.push(UiOutputAction::Hw(HwCommand::SwitchProfile(slot)));
                    }
                }
                ui.add_space(2.0);
            }
        }
    }

    // =========================================================================
    // TOP HEADER BAR (56px: Title + Profile Chip + Primary/Secondary Actions)
    // =========================================================================
    fn render_top_bar(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let lang = self.config.language;
        let mut flush_now = false;
        ui.horizontal(|ui| {
            let title = match self.active_tab {
                ActiveTab::DpiSensor => lang.pick("Cảm biến & DPI", "Sensor & DPI"),
                ActiveTab::Buttons => lang.pick("Gán nút chuột", "Button Mapping"),
                ActiveTab::Scroll => lang.pick("Con lăn & Chống cuộn nhầm", "Scroll & Filter"),
                ActiveTab::DeviceSystem => lang.pick("Thiết bị & Hệ thống", "Device & System"),
            };
            ui.label(sb_text(title, 16.0, TEXT_PRIMARY));
            ui.add_space(6.0);

            // Compact inline-editable Profile chip
            let slot_idx = (self.selected_slot as usize).saturating_sub(1).min(4);
            Frame::new()
                .fill(BG_SURFACE)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("P{}:", self.selected_slot))
                                .monospace()
                                .size(11.5)
                                .color(ACCENT_BLUE),
                        );
                        let ed =
                            egui::TextEdit::singleline(&mut self.config.profile_names[slot_idx])
                                .char_limit(24)
                                .desired_width(110.0)
                                .frame(false)
                                .font(FontId::proportional(12.0))
                                .text_color(TEXT_SECONDARY);
                        let ed_resp = ui.add(ed);
                        if ed_resp.changed() {
                            self.config_dirty_since = Some(Instant::now());
                        }
                        if ed_resp.lost_focus() && self.flush_pending_config_save() {
                            flush_now = true;
                        }
                    });
                });

            // Quick switch hardware active pill if inspecting a non-active slot
            let is_hw_active = self.snapshot.active_profile_slot == self.selected_slot;
            let slot_enabled = self
                .draft_dir
                .as_ref()
                .map(|d| d.enabled[slot_idx])
                .unwrap_or(self.selected_slot == 1);
            if self.snapshot.connected && !self.draft_profiles.is_empty() {
                if is_hw_active {
                    status_pill(
                        ui,
                        lang.pick("Đang chạy trên chuột", "Active on mouse"),
                        STATUS_GREEN,
                        STATUS_GREEN_DIM,
                    );
                } else if slot_enabled
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(
                                    lang.pick("Kích hoạt chế độ này", "Activate profile"),
                                )
                                .size(11.5)
                                .color(ACCENT_BLUE),
                            )
                            .fill(ACCENT_BLUE_DIM)
                            .stroke(Stroke::new(1.0_f32, ACCENT_BLUE.linear_multiply(0.6)))
                            .corner_radius(CornerRadius::same(6)),
                        )
                        .clicked()
                {
                    actions.push(UiOutputAction::Hw(HwCommand::SwitchProfile(
                        self.selected_slot,
                    )));
                }
            }

            // Right Actions
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let save_label = if self.busy {
                    lang.pick("Đang ghi...", "Saving...")
                } else if is_dirty {
                    lang.pick("Lưu vào chuột •", "Save to mouse •")
                } else {
                    lang.pick("Lưu vào chuột", "Save to mouse")
                };

                let save_btn = egui::Button::new(sb_text(
                    save_label,
                    12.5,
                    if is_dirty || !self.draft_profiles.is_empty() {
                        TEXT_ON_WHITE
                    } else {
                        TEXT_MUTED
                    },
                ))
                .fill(if is_dirty {
                    ACCENT_WHITE
                } else if !self.draft_profiles.is_empty() {
                    Color32::from_rgb(228, 228, 232)
                } else {
                    BG_CONTROL
                })
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(136.0, 32.0));

                if ui
                    .add_enabled(!self.busy && !self.draft_profiles.is_empty(), save_btn)
                    .clicked()
                {
                    if let Some(dir) = self.draft_dir.clone() {
                        let active_dpi = self
                            .draft_profiles
                            .iter()
                            .find(|p| p.slot == self.selected_slot)
                            .map(|p| p.default_dpi_idx)
                            .unwrap_or(0);
                        actions.push(UiOutputAction::Hw(HwCommand::SaveProfiles {
                            directory: dir,
                            profiles: self.draft_profiles.clone(),
                            active_slot: self.selected_slot,
                            active_dpi_idx: active_dpi,
                        }));
                    }
                }

                if is_dirty
                    && !self.busy
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new(lang.pick("Hoàn tác", "Revert"))
                                    .size(12.5)
                                    .color(STATUS_AMBER),
                            )
                            .fill(STATUS_AMBER_DIM)
                            .stroke(Stroke::new(1.0_f32, STATUS_AMBER.linear_multiply(0.5)))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(82.0, 32.0)),
                        )
                        .on_hover_text(lang.pick(
                            "Hủy các chỉnh sửa chưa lưu và quay về cấu hình hiện trên chuột",
                            "Discard unsaved edits and revert to mouse settings",
                        ))
                        .clicked()
                {
                    self.draft_dir = self.snapshot.directory.clone();
                    self.draft_profiles = self.snapshot.profiles.clone();
                    if let Some(p) = self
                        .draft_profiles
                        .iter()
                        .find(|p| p.slot == self.selected_slot)
                    {
                        let cur = self.selected_stage.min(4);
                        if !p.stages[cur].enabled {
                            let def_i = (p.default_dpi_idx as usize).min(4);
                            self.selected_stage = if p.stages[def_i].enabled {
                                def_i
                            } else {
                                p.stages.iter().position(|s| s.enabled).unwrap_or(0)
                            };
                        }
                    }
                    self.set_toast(
                        false,
                        lang.pick(
                            "Đã hoàn tác các thay đổi chưa lưu",
                            "Reverted unsaved changes",
                        )
                        .into(),
                    );
                }

                ui.add_space(2.0);

                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(lang.pick("Ẩn khay", "Minimize"))
                                .size(12.5)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(82.0, 32.0)),
                    )
                    .on_hover_text(lang.pick(
                        "Thu xuống khay hệ thống (0% CPU/GPU, giải phóng toàn bộ VRAM)",
                        "Minimize to system tray (0% CPU/GPU, frees all VRAM)",
                    ))
                    .clicked()
                {
                    actions.push(UiOutputAction::HideToTray);
                }

                if ui
                    .add_enabled(
                        !self.busy,
                        egui::Button::new(
                            RichText::new(lang.pick("Đọc lại", "Refresh"))
                                .size(12.5)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(78.0, 32.0)),
                    )
                    .clicked()
                {
                    self.force_sync_next_snapshot = true;
                    actions.push(UiOutputAction::Hw(HwCommand::RefreshAll));
                }
            });
        });

        if flush_now {
            actions.push(UiOutputAction::SyncTray);
        }
    }

    // =========================================================================
    // CENTER WORKSPACE DISPATCHER
    // =========================================================================
    fn render_main_view(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let lang = self.config.language;
        if self.draft_profiles.is_empty()
            && !matches!(self.active_tab, ActiveTab::DeviceSystem | ActiveTab::Scroll)
        {
            if self.busy {
                obsidian_card(ui, 28, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(20.0);
                        ui.label(sb_text(
                            lang.pick(
                                "Đang kết nối chuột Logitech...",
                                "Connecting to Logitech mouse...",
                            ),
                            16.0,
                            TEXT_PRIMARY,
                        ));
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(lang.pick(
                                "Đang đọc cấu hình bộ nhớ tích hợp và dải cảm biến từ thiết bị.",
                                "Reading onboard memory profiles and sensor capabilities from the device.",
                            ))
                            .size(12.5)
                            .color(TEXT_SECONDARY),
                        );
                        ui.add_space(20.0);
                    });
                });
                return;
            }
            if let Some(desc) = self.snapshot.onboard_desc.filter(|d| {
                self.snapshot.connected && d.profile_format_id != SUPPORTED_WRITE_PROFILE_FORMAT
            }) {
                obsidian_card(ui, 28, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(16.0);
                        ui.label(sb_text(
                            &if lang == Language::En {
                                format!(
                                    "{} is running in Safe Read-Only mode",
                                    self.snapshot.display_name
                                )
                            } else {
                                format!(
                                    "{} đang chạy ở chế độ Chỉ Đọc An Toàn",
                                    self.snapshot.display_name
                                )
                            },
                            16.0,
                            TEXT_PRIMARY,
                        ));
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(if lang == Language::En {
                                format!(
                                    "This mouse uses memory format 0x{:02X} (LogiLite currently supports full writing for format 0x{:02X} such as PRO X SUPERLIGHT 2). To protect onboard memory, DPI and button editing are safely locked.",
                                    desc.profile_format_id, SUPPORTED_WRITE_PROFILE_FORMAT
                                )
                            } else {
                                format!(
                                    "Chuột này sử dụng định dạng bộ nhớ 0x{:02X} (LogiLite hiện hỗ trợ ghi đầy đủ cho định dạng 0x{:02X} như PRO X SUPERLIGHT 2). Để bảo vệ bộ nhớ chuột, tính năng chỉnh sửa DPI/Phím đã được khóa an toàn.",
                                    desc.profile_format_id, SUPPORTED_WRITE_PROFILE_FORMAT
                                )
                            })
                            .size(12.5)
                            .color(TEXT_SECONDARY),
                        );
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(lang.pick(
                                "Bạn vẫn có thể dùng theo dõi % pin thời gian thực trên khay hệ thống, Chế độ bề mặt di chuột, Tốc độ cuộn Windows và Sao lưu gốc.",
                                "You can still use real-time tray battery monitoring, Gaming Surface Mode, Windows scroll speed, and factory backups.",
                            ))
                            .size(12.0)
                            .color(TEXT_MUTED),
                        );
                        ui.add_space(16.0);
                        if ui
                            .add(
                                egui::Button::new(sb_text(
                                    lang.pick("Mở Thiết bị & Hệ thống", "Open Device & System"),
                                    12.5,
                                    TEXT_ON_WHITE,
                                ))
                                .fill(ACCENT_WHITE)
                                .corner_radius(CornerRadius::same(8))
                                .min_size(Vec2::new(176.0, 34.0)),
                            )
                            .clicked()
                        {
                            self.active_tab = ActiveTab::DeviceSystem;
                        }
                        ui.add_space(16.0);
                    });
                });
                return;
            }
            obsidian_card(ui, 28, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(16.0);
                    ui.label(sb_text(
                        lang.pick(
                            "Chưa đọc được cấu hình từ chuột Logitech",
                            "Unable to read Logitech mouse configuration",
                        ),
                        16.0,
                        TEXT_PRIMARY,
                    ));
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(lang.pick(
                            "Kiểm tra đầu thu Lightspeed (hoặc cáp USB-C), sau đó di chuyển nhẹ chuột để đánh thức khỏi chế độ ngủ.",
                            "Check your LIGHTSPEED receiver (or USB-C cable), then move the mouse slightly to wake it from sleep.",
                        ))
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                    );
                    ui.add_space(16.0);
                    if ui
                        .add(
                            egui::Button::new(sb_text(
                                lang.pick("Kết nối lại ngay", "Reconnect now"),
                                12.5,
                                TEXT_ON_WHITE,
                            ))
                            .fill(ACCENT_WHITE)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(150.0, 34.0)),
                        )
                        .clicked()
                    {
                        actions.push(UiOutputAction::Hw(HwCommand::RefreshAll));
                    }
                    ui.add_space(16.0);
                });
            });
            return;
        }

        egui::ScrollArea::vertical()
            .id_salt("obsidian_main_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| match self.active_tab {
                ActiveTab::DpiSensor => self.render_view_dpi_sensor(ui, is_dirty, actions),
                ActiveTab::Buttons => self.render_view_buttons(ui),
                ActiveTab::Scroll => self.render_view_scroll(ui, actions),
                ActiveTab::DeviceSystem => self.render_view_device_system(ui, actions),
            });
    }

    // =========================================================================
    // VIEW 1: CẢM BIẾN & DPI (Segmented Rate/LOD + Master-Detail 5-Stage DPI)
    // =========================================================================
    fn render_view_dpi_sensor(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let Some(p_idx) = self
            .draft_profiles
            .iter()
            .position(|p| p.slot == self.selected_slot)
        else {
            return;
        };

        let lang = self.config.language;
        let wireless_mask = self.snapshot.supported_wireless_rate_mask;
        let wired_mask = self.snapshot.supported_wired_rate_mask;
        let is_active_slot = self.snapshot.active_profile_slot == self.selected_slot;
        let live_dpi_idx = self.snapshot.active_dpi_idx;
        let mut config_changed = false;

        // Top 2-Column Row: Polling Rate + LOD/XY
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let total_w = ui.available_width();
            let gap = 16.0;
            let right_w = 290.0_f32.min(total_w * 0.35);
            let left_w = (total_w - right_w - gap).max(320.0);

            // Left Card: Polling Rate Segmented Control
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 146.0),
                Layout::top_down(Align::Min),
                |ui| {
                    obsidian_card(ui, 16, |ui| {
                        ui.set_min_height(112.0);
                        let prof = &mut self.draft_profiles[p_idx];
                        ui.horizontal(|ui| {
                            ui.label(sb_text(
                                lang.pick("Tần số phản hồi (Polling Rate)", "Polling Rate"),
                                13.0,
                                TEXT_PRIMARY,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let cur_hz = report_rate_hz(prof.wireless_rate_idx);
                                let cur_lat = report_rate_latency_label(prof.wireless_rate_idx);
                                ui.label(
                                    RichText::new(format!("{} Hz • {}", cur_hz, cur_lat))
                                        .monospace()
                                        .strong()
                                        .size(12.0)
                                        .color(ACCENT_BLUE),
                                );
                            });
                        });
                        ui.add_space(10.0);

                        let rate_labels = ["125", "250", "500", "1K", "2K", "4K", "8K"];
                        let mut sel_rate = prof.wireless_rate_idx as usize;
                        if segmented_control(
                            ui,
                            &rate_labels,
                            &mut sel_rate,
                            Some(wireless_mask),
                            true,
                        ) {
                            prof.wireless_rate_idx = sel_rate as u8;
                            if prof.sync_wired_rate {
                                prof.wired_rate_idx = (sel_rate as u8).min(3);
                            }
                        }

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            let mut sync = prof.sync_wired_rate;
                            if ui
                                .checkbox(
                                    &mut sync,
                                    RichText::new(lang.pick(
                                        "Đồng bộ tối đa 1000 Hz khi cắm cáp USB-C",
                                        "Sync up to 1000 Hz over USB-C cable",
                                    ))
                                    .size(11.5)
                                    .color(TEXT_MUTED),
                                )
                                .changed()
                            {
                                prof.sync_wired_rate = sync;
                                if sync {
                                    prof.wired_rate_idx = prof.wireless_rate_idx.min(3);
                                }
                            }

                            if !prof.sync_wired_rate {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    for idx in (0..4usize).rev() {
                                        if (wired_mask & (1 << idx)) == 0 {
                                            continue;
                                        }
                                        let sel = prof.wired_rate_idx == idx as u8;
                                        if ui
                                            .selectable_label(
                                                sel,
                                                format!("{}Hz", REPORT_RATES_HZ[idx]),
                                            )
                                            .clicked()
                                        {
                                            prof.wired_rate_idx = idx as u8;
                                        }
                                    }
                                });
                            } else if prof.wireless_rate_idx >= 5 {
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(
                                            lang.pick("Hao pin cao hơn", "Higher battery drain"),
                                        )
                                        .size(11.0)
                                        .color(STATUS_AMBER),
                                    );
                                });
                            }
                        });
                    });
                },
            );

            ui.add_space(gap);

            // Right Card: LOD + Split XY Toggle
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 146.0),
                Layout::top_down(Align::Min),
                |ui| {
                    obsidian_card(ui, 16, |ui| {
                        ui.set_min_height(112.0);
                        let st_i = self.selected_stage.min(4);
                        let mut applied_lod: Option<Lod> = None;
                        ui.horizontal(|ui| {
                            ui.label(sb_text(
                                lang.pick("Độ cao nhận bề mặt (LOD)", "Lift-Off Distance (LOD)"),
                                13.0,
                                TEXT_PRIMARY,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(lang.pick("Áp mọi mức", "Apply all"))
                                                .size(11.0)
                                                .color(TEXT_SECONDARY),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .corner_radius(CornerRadius::same(5)),
                                    )
                                    .on_hover_text(lang.pick(
                                        "Áp dụng mức LOD đang chọn cho cả 5 stage DPI",
                                        "Apply selected LOD to all 5 DPI stages",
                                    ))
                                    .clicked()
                                {
                                    let lod = self.draft_profiles[p_idx].stages[st_i].lod;
                                    for s in &mut self.draft_profiles[p_idx].stages {
                                        s.lod = lod;
                                    }
                                    applied_lod = Some(lod);
                                }
                            });
                        });
                        if let Some(lod) = applied_lod {
                            self.set_toast(
                                false,
                                if lang == Language::En {
                                    format!("Applied {} LOD to all DPI stages", lod.label(lang))
                                } else {
                                    format!("Đã áp LOD {} cho tất cả mức DPI", lod.label(lang))
                                },
                            );
                        }
                        ui.add_space(10.0);

                        let prof = &mut self.draft_profiles[p_idx];
                        let mut lod_idx = match prof.stages[st_i].lod {
                            Lod::Low => 0,
                            Lod::Medium => 1,
                            Lod::High => 2,
                        };
                        let lod_labels = if lang == Language::En {
                            ["Low", "Medium", "High"]
                        } else {
                            ["Thấp", "Trung bình", "Cao"]
                        };
                        if segmented_control(ui, &lod_labels, &mut lod_idx, None, true) {
                            prof.stages[st_i].lod = match lod_idx {
                                0 => Lod::Low,
                                2 => Lod::High,
                                _ => Lod::Medium,
                            };
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    lang.pick(
                                        "Tách riêng DPI trục X / Y",
                                        "Separate X / Y axis DPI",
                                    ),
                                )
                                .size(11.5)
                                .color(TEXT_SECONDARY),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut split = self.config.split_xy_dpi;
                                if toggle_switch(ui, &mut split) {
                                    self.config.split_xy_dpi = split;
                                    config_changed = true;
                                    if !split {
                                        for st in &mut self.draft_profiles[p_idx].stages {
                                            st.dpi_y = st.dpi_x;
                                        }
                                    }
                                }
                            });
                        });
                    });
                },
            );
        });

        ui.add_space(16.0);

        // Master-Detail 5-Stage DPI Card
        let dpi_ranges = &self.snapshot.dpi_ranges;
        obsidian_card(ui, 18, |ui| {
            let prof = &mut self.draft_profiles[p_idx];
            ui.horizontal(|ui| {
                ui.label(sb_text(
                    lang.pick("Các mức DPI (lưu trong chuột)", "DPI Stages (onboard)"),
                    13.0,
                    TEXT_PRIMARY,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(lang.pick(
                            "Chọn một mức bên dưới để tinh chỉnh chi tiết",
                            "Select a stage below to fine-tune",
                        ))
                        .size(11.5)
                        .color(TEXT_MUTED),
                    );
                });
            });
            ui.add_space(12.0);

            // 5 Stage Selector Chips Strip
            let gap = 10.0;
            let chip_w = ((ui.available_width() - gap * 4.0) / 5.0)
                .floor()
                .max(100.0);
            let enabled_count = prof.enabled_stage_count();

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for i in 0..5usize {
                    let st = prof.stages[i];
                    let is_sel = self.selected_stage == i;
                    let is_def = prof.default_dpi_idx == i as u8;
                    let is_shift = prof.shift_dpi_idx == i as u8;
                    let is_live = is_active_slot && st.enabled && live_dpi_idx == i as u8;
                    let dot_col = if st.enabled {
                        STAGE_DOTS[i]
                    } else {
                        TEXT_MUTED
                    };

                    let mut chip_clicked = false;
                    ui.allocate_ui_with_layout(
                        Vec2::new(chip_w, 68.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            let resp = Frame::new()
                                .fill(if is_sel { BG_CONTROL } else { BG_RECESSED })
                                .stroke(Stroke::new(
                                    if is_sel { 1.5_f32 } else { 1.0_f32 },
                                    if is_sel { ACCENT_BLUE } else { BORDER_SUBTLE },
                                ))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width((chip_w - 24.0).max(60.0));
                                    ui.horizontal(|ui| {
                                        let (d, _) = ui
                                            .allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                        ui.painter().circle_filled(d.center(), 3.2, dot_col);
                                        ui.label(
                                            RichText::new(format!(
                                                "{} {}",
                                                lang.pick("Mức", "Stage"),
                                                i + 1
                                            ))
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if is_live {
                                                    ui.label(sb_text(
                                                        lang.pick("Đang dùng", "Active"),
                                                        10.0,
                                                        STATUS_GREEN,
                                                    ));
                                                } else if is_def {
                                                    ui.label(sb_text(
                                                        lang.pick("Mặc định", "Default"),
                                                        10.0,
                                                        STATUS_GREEN,
                                                    ));
                                                } else if is_shift {
                                                    ui.label(sb_text("Shift", 10.0, STATUS_AMBER));
                                                }
                                            },
                                        );
                                    });
                                    ui.add_space(4.0);
                                    let dpi_str = if st.enabled {
                                        if st.dpi_x != st.dpi_y {
                                            format!("{}×{}", st.dpi_x, st.dpi_y)
                                        } else {
                                            format!("{} DPI", st.dpi_x)
                                        }
                                    } else {
                                        lang.pick("Đã tắt", "Disabled").into()
                                    };
                                    ui.label(
                                        RichText::new(dpi_str)
                                            .monospace()
                                            .strong()
                                            .size(15.0)
                                            .color(if !st.enabled {
                                                TEXT_MUTED
                                            } else if is_sel {
                                                TEXT_PRIMARY
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    );
                                });

                            if resp
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                chip_clicked = true;
                            }
                        },
                    );
                    if chip_clicked {
                        self.selected_stage = i;
                    }
                    if i < 4 {
                        ui.add_space(gap);
                    }
                }
            });

            ui.add_space(14.0);

            // Hero Precision Editor Box for `selected_stage`
            let si = self.selected_stage.min(4);
            Frame::new()
                .fill(BG_RECESSED)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(22, 20))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());

                    if !prof.stages[si].enabled {
                        ui.vertical_centered(|ui| {
                            ui.add_space(18.0);
                            ui.label(sb_text(
                                &if lang == Language::En {
                                    format!("DPI Stage {} is currently disabled", si + 1)
                                } else {
                                    format!("Mức DPI {} hiện đang tắt", si + 1)
                                },
                                15.0,
                                TEXT_PRIMARY,
                            ));
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(lang.pick(
                                    "Bật mức này để thêm một cấp DPI mới khi chuyển vòng bằng nút chuột.",
                                    "Enable this stage to add another DPI step when cycling with mouse buttons.",
                                ))
                                .size(12.0)
                                .color(TEXT_SECONDARY),
                            );
                            ui.add_space(12.0);
                            if ui
                                .add(
                                    egui::Button::new(sb_text(
                                        &format!("{} {}", lang.pick("Bật Mức", "Enable Stage"), si + 1),
                                        12.5,
                                        TEXT_ON_WHITE,
                                    ))
                                    .fill(ACCENT_WHITE)
                                    .corner_radius(CornerRadius::same(8))
                                    .min_size(Vec2::new(130.0, 34.0)),
                                )
                                .clicked()
                            {
                                prof.stages[si].enabled = true;
                            }
                            ui.add_space(18.0);
                        });
                        return;
                    }

                    // Top Hero Readout + Stage Action Pills
                    ui.horizontal(|ui| {
                        let min_dpi = dpi_ranges.first().map(|r| r.min).unwrap_or(100);
                        let max_dpi = dpi_ranges.last().map(|r| r.max).unwrap_or(44000);
                        let cur_x = prof.stages[si].dpi_x;
                        let cur_y = prof.stages[si].dpi_y;
                        let hero_val = if cur_x != cur_y {
                            format!("{} × {}", cur_x, cur_y)
                        } else {
                            format!("{}", cur_x)
                        };
                        ui.label(
                            RichText::new(hero_val)
                                .monospace()
                                .strong()
                                .size(38.0)
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("DPI")
                                .strong()
                                .size(14.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(10.0);

                        // Exact input DragValue + adaptive Stepper buttons (always >= hardware step)
                        let mut dx_val = prof.stages[si].dpi_x;
                        let hw_step = dpi_step_at(dx_val, dpi_ranges);
                        let btn_delta = 50u16.max(hw_step);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("-{}", btn_delta))
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(42.0, 28.0)),
                            )
                            .clicked()
                        {
                            let v = snap_dpi(dx_val.saturating_sub(btn_delta), dpi_ranges);
                            prof.stages[si].dpi_x = v;
                            if !self.config.split_xy_dpi {
                                prof.stages[si].dpi_y = v;
                            }
                        }

                        if ui
                            .add(
                                egui::DragValue::new(&mut dx_val)
                                    .range(min_dpi..=max_dpi)
                                    .speed(hw_step.max(5) as f64),
                            )
                            .changed()
                        {
                            let v = snap_dpi(dx_val, dpi_ranges);
                            prof.stages[si].dpi_x = v;
                            if !self.config.split_xy_dpi {
                                prof.stages[si].dpi_y = v;
                            }
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(format!("+{}", btn_delta))
                                        .size(11.5)
                                        .color(TEXT_PRIMARY),
                                )
                                .fill(BG_CONTROL)
                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(42.0, 28.0)),
                            )
                            .clicked()
                        {
                            let v = snap_dpi(dx_val.saturating_add(btn_delta), dpi_ranges);
                            prof.stages[si].dpi_x = v;
                            if !self.config.split_xy_dpi {
                                prof.stages[si].dpi_y = v;
                            }
                        }

                        // Right-aligned role pills
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if enabled_count > 1
                                && ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(lang.pick("Tắt mức", "Disable"))
                                                .size(11.5)
                                                .color(STATUS_RED),
                                        )
                                        .fill(STATUS_RED_DIM)
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            STATUS_RED.linear_multiply(0.45),
                                        ))
                                        .corner_radius(CornerRadius::same(6))
                                        .min_size(Vec2::new(68.0, 28.0)),
                                    )
                                    .clicked()
                            {
                                prof.stages[si].enabled = false;
                                if let Some(first) = prof.stages.iter().position(|s| s.enabled) {
                                    if prof.default_dpi_idx == si as u8 {
                                        prof.default_dpi_idx = first as u8;
                                    }
                                    if prof.shift_dpi_idx == si as u8 {
                                        prof.shift_dpi_idx = first as u8;
                                    }
                                    self.selected_stage = first;
                                }
                                return;
                            }

                            if is_active_slot {
                                let is_live = live_dpi_idx == si as u8;
                                let stage_saved = self
                                    .snapshot
                                    .profiles
                                    .iter()
                                    .find(|p| p.slot == self.selected_slot)
                                    .is_some_and(|p| p.stages[si].enabled);
                                let can_activate = !is_dirty && !self.busy && stage_saved && !is_live;
                                let act_btn = egui::Button::new(
                                    RichText::new(if is_live {
                                        lang.pick("Đang chạy", "Active")
                                    } else {
                                        lang.pick("Kích hoạt ngay", "Activate")
                                    })
                                    .size(11.5)
                                    .color(if is_live {
                                        STATUS_GREEN
                                    } else if can_activate {
                                        TEXT_PRIMARY
                                    } else {
                                        TEXT_MUTED
                                    }),
                                )
                                .fill(if is_live {
                                    STATUS_GREEN_DIM
                                } else {
                                    BG_CONTROL
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if is_live {
                                        STATUS_GREEN.linear_multiply(0.5)
                                    } else {
                                        BORDER_SUBTLE
                                    },
                                ))
                                .corner_radius(CornerRadius::same(6))
                                .min_size(Vec2::new(92.0, 28.0));
                                let resp = ui.add_enabled(is_live || can_activate, act_btn);
                                let resp = if !is_live && !can_activate {
                                    resp.on_disabled_hover_text(lang.pick(
                                        "Lưu vào chuột trước khi kích hoạt mức DPI mới",
                                        "Save to mouse before activating this DPI stage",
                                    ))
                                } else {
                                    resp
                                };
                                if resp.clicked() && can_activate {
                                    actions.push(UiOutputAction::Hw(HwCommand::SetActiveDpiStage(
                                        si as u8,
                                    )));
                                }
                            }

                            let is_shift = prof.shift_dpi_idx == si as u8;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("DPI Shift")
                                            .size(11.5)
                                            .color(if is_shift {
                                                STATUS_AMBER
                                            } else {
                                                TEXT_SECONDARY
                                            }),
                                    )
                                    .fill(if is_shift {
                                        STATUS_AMBER_DIM
                                    } else {
                                        BG_CONTROL
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_shift {
                                            STATUS_AMBER
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(74.0, 28.0)),
                                )
                                .clicked()
                            {
                                prof.shift_dpi_idx = si as u8;
                            }

                            let is_def = prof.default_dpi_idx == si as u8;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(lang.pick(
                                            "Đặt làm Mặc định",
                                            "Set Default",
                                        ))
                                        .size(11.5)
                                        .color(if is_def {
                                            TEXT_PRIMARY
                                        } else {
                                            TEXT_SECONDARY
                                        }),
                                    )
                                    .fill(if is_def {
                                        ACCENT_BLUE_DIM
                                    } else {
                                        BG_CONTROL
                                    })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_def {
                                            ACCENT_BLUE
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(118.0, 28.0)),
                                )
                                .clicked()
                            {
                                prof.default_dpi_idx = si as u8;
                            }
                        });
                    });

                    if !prof.stages[si].enabled {
                        return;
                    }

                    ui.add_space(14.0);

                    // Sleek Custom-Painted Logarithmic DPI Slider (Axis X or Unified)
                    let label_x = if self.config.split_xy_dpi {
                        Some(lang.pick("Trục X (Ngang)", "X Axis (Horiz.)"))
                    } else {
                        None
                    };
                    let mut dpi_x = prof.stages[si].dpi_x;
                    if precision_dpi_slider(ui, ("dpi_x", p_idx, si), label_x, &mut dpi_x, dpi_ranges)
                    {
                        prof.stages[si].dpi_x = dpi_x;
                        if !self.config.split_xy_dpi {
                            prof.stages[si].dpi_y = dpi_x;
                        }
                    }

                    if self.config.split_xy_dpi {
                        ui.add_space(10.0);
                        let mut dpi_y = prof.stages[si].dpi_y;
                        if precision_dpi_slider(
                            ui,
                            ("dpi_y", p_idx, si),
                            Some(lang.pick("Trục Y (Dọc)", "Y Axis (Vert.)")),
                            &mut dpi_y,
                            dpi_ranges,
                        ) {
                            prof.stages[si].dpi_y = dpi_y;
                        }
                    }

                    ui.add_space(14.0);

                    // Quick DPI Presets
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(lang.pick("Chọn nhanh:", "Presets:"))
                                .size(12.0)
                                .color(TEXT_SECONDARY),
                        );
                        ui.add_space(4.0);
                        for &preset in &[400u16, 800, 1200, 1600, 2400, 3200] {
                            let is_cur = prof.stages[si].dpi_x == preset;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("{}", preset))
                                            .monospace()
                                            .strong()
                                            .size(12.0)
                                            .color(if is_cur {
                                                TEXT_ON_WHITE
                                            } else {
                                                TEXT_PRIMARY
                                            }),
                                    )
                                    .fill(if is_cur { ACCENT_WHITE } else { BG_CONTROL })
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_cur {
                                            ACCENT_WHITE
                                        } else {
                                            BORDER_SUBTLE
                                        },
                                    ))
                                    .corner_radius(CornerRadius::same(6))
                                    .min_size(Vec2::new(56.0, 28.0)),
                                )
                                .clicked()
                            {
                                prof.stages[si].dpi_x = preset;
                                if !self.config.split_xy_dpi {
                                    prof.stages[si].dpi_y = preset;
                                }
                            }
                        }
                    });
                });
        });

        if config_changed {
            let _ = config::save_config(&self.config);
        }
    }

    // =========================================================================
    // VIEW 2: PHÍM BẤM (GPX2 Studio Illustration + List + Categorized Picker)
    // =========================================================================
    fn render_view_buttons(&mut self, ui: &mut egui::Ui) {
        let lang = self.config.language;
        let Some(p_idx) = self
            .draft_profiles
            .iter()
            .position(|p| p.slot == self.selected_slot)
        else {
            return;
        };

        let has_left = self.draft_profiles[p_idx].has_left_click();
        if !has_left {
            Frame::new()
                .fill(STATUS_RED_DIM)
                .stroke(Stroke::new(1.0_f32, STATUS_RED))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(sb_text(
                        lang.pick(
                            "Cảnh báo an toàn: Phải có ít nhất 1 nút gán 'Chuột trái (Left Click)' trước khi lưu vào bộ nhớ chuột.",
                            "Safety guard: Keep at least 1 button mapped to 'Left Click' before saving to onboard memory.",
                        ),
                        12.5,
                        Color32::from_rgb(254, 202, 202),
                    ));
                });
            ui.add_space(12.0);
        }

        let total_w = ui.available_width();
        let gap = 16.0;
        let left_w = 340.0_f32.min(total_w * 0.40);
        let right_w = (total_w - left_w - gap).max(360.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // Left: GPX Superlight 2 Vector Studio Stage
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 550.0),
                Layout::top_down(Align::Min),
                |ui| {
                    obsidian_card(ui, 18, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.label(sb_text(
                            lang.pick(
                                "SƠ ĐỒ 5 NÚT G PRO X SUPERLIGHT 2",
                                "G PRO X SUPERLIGHT 2 — 5-BUTTON MAP",
                            ),
                            11.0,
                            TEXT_MUTED,
                        ));
                        ui.add_space(8.0);
                        let (rect, _) = ui.allocate_exact_size(
                            Vec2::new((left_w - 36.0).max(240.0), 420.0),
                            Sense::hover(),
                        );
                        self.paint_gpx2_studio_mouse(ui, rect, p_idx);
                        ui.add_space(8.0);
                        let b = self.selected_button.min(4);
                        let bnames = if lang == Language::En {
                            [
                                "1. Left Click",
                                "2. Right Click",
                                "3. Middle Click",
                                "4. Back (M4)",
                                "5. Forward (M5)",
                            ]
                        } else {
                            [
                                "1. Chuột trái (Left)",
                                "2. Chuột phải (Right)",
                                "3. Con lăn (Middle)",
                                "4. Nút hông sau (Back / M4)",
                                "5. Nút hông trước (Forward / M5)",
                            ]
                        };
                        ui.label(sb_text(
                            &format!("{}: {}", lang.pick("Đang chọn", "Selected"), bnames[b]),
                            12.0,
                            ACCENT_BLUE,
                        ));
                    });
                    });
                },
            );

            ui.add_space(gap);

            // Right: 5-Button Selector + Categorized Action Picker
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 550.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.vertical(|ui| {
                    let button_names = if lang == Language::En {
                        [
                            "1. Left Click",
                            "2. Right Click",
                            "3. Middle Click",
                            "4. Back (M4)",
                            "5. Forward (M5)",
                        ]
                    } else {
                        [
                            "1. Chuột trái (Left)",
                            "2. Chuột phải (Right)",
                            "3. Con lăn (Middle)",
                            "4. Nút hông sau (M4)",
                            "5. Nút hông trước (M5)",
                        ]
                    };

                    obsidian_card(ui, 14, |ui| {
                        for b in 0..5 {
                            let sel = self.selected_button == b;
                            let cur_lbl = self.draft_profiles[p_idx].buttons[b].label(lang);
                            let resp = Frame::new()
                                .fill(if sel { BG_CONTROL } else { BG_RECESSED })
                                .stroke(Stroke::new(
                                    if sel { 1.5_f32 } else { 1.0_f32 },
                                    if sel { ACCENT_BLUE } else { BORDER_SUBTLE },
                                ))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(12, 9))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(sb_text(button_names[b], 12.5, TEXT_PRIMARY));
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.label(
                                                RichText::new(cur_lbl).size(12.0).color(if sel {
                                                    ACCENT_BLUE
                                                } else {
                                                    TEXT_SECONDARY
                                                }),
                                            );
                                        });
                                    });
                                });
                            if resp
                                .response
                                .interact(Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.selected_button = b;
                            }
                            if b < 4 {
                                ui.add_space(5.0);
                            }
                        }
                    });

                    ui.add_space(14.0);

                    // Categorized Action Picker Card
                    obsidian_card(ui, 16, |ui| {
                        let b = self.selected_button.min(4);
                        ui.label(sb_text(
                            &format!(
                                "{} #{}",
                                lang.pick("CHỌN HÀNH ĐỘNG CHO NÚT", "CHOOSE ACTION FOR BUTTON"),
                                b + 1
                            ),
                            11.5,
                            TEXT_MUTED,
                        ));
                        ui.add_space(10.0);

                        let mut cat_idx = match self.action_cat {
                            ButtonActionCategory::Mouse => 0,
                            ButtonActionCategory::DpiProfile => 1,
                            ButtonActionCategory::Media => 2,
                            ButtonActionCategory::Keyboard => 3,
                        };
                        let cat_labels = if lang == Language::En {
                            ["Mouse & Scroll", "DPI & Profiles", "Media", "Shortcuts"]
                        } else {
                            ["Chuột & Cuộn", "DPI & Chế độ", "Media", "Phím tắt"]
                        };
                        if segmented_control(ui, &cat_labels, &mut cat_idx, None, true) {
                            self.action_cat = match cat_idx {
                                1 => ButtonActionCategory::DpiProfile,
                                2 => ButtonActionCategory::Media,
                                3 => ButtonActionCategory::Keyboard,
                                _ => ButtonActionCategory::Mouse,
                            };
                        }

                        ui.add_space(12.0);
                        let binding = &mut self.draft_profiles[p_idx].buttons[b];

                        match self.action_cat {
                            ButtonActionCategory::Mouse => {
                                ui.horizontal_wrapped(|ui| {
                                    let items = [
                                        (lang.pick("Chuột trái", "Left Click"), ButtonBinding::LEFT_CLICK),
                                        (lang.pick("Chuột phải", "Right Click"), ButtonBinding::RIGHT_CLICK),
                                        (lang.pick("Chuột giữa", "Middle Click"), ButtonBinding::MIDDLE_CLICK),
                                        ("Back (M4)", ButtonBinding::BACK),
                                        ("Forward (M5)", ButtonBinding::FORWARD),
                                        (
                                            lang.pick("Cuộn lên", "Scroll Up"),
                                            ButtonBinding::Special(SpecialAction::ScrollUp),
                                        ),
                                        (
                                            lang.pick("Cuộn xuống", "Scroll Down"),
                                            ButtonBinding::Special(SpecialAction::ScrollDown),
                                        ),
                                        (
                                            lang.pick("Cuộn ngang trái", "Tilt Left"),
                                            ButtonBinding::Special(SpecialAction::TiltLeft),
                                        ),
                                        (
                                            lang.pick("Cuộn ngang phải", "Tilt Right"),
                                            ButtonBinding::Special(SpecialAction::TiltRight),
                                        ),
                                        (
                                            lang.pick("Tắt nút", "Disable Button"),
                                            ButtonBinding::Special(SpecialAction::Disabled),
                                        ),
                                    ];
                                    for (lbl, target) in items {
                                        if pill_choice(ui, lbl, *binding == target) {
                                            *binding = target;
                                        }
                                    }
                                });
                            }
                            ButtonActionCategory::DpiProfile => {
                                ui.horizontal_wrapped(|ui| {
                                    for act in [
                                        SpecialAction::CycleDpi,
                                        SpecialAction::NextDpi,
                                        SpecialAction::PrevDpi,
                                        SpecialAction::DefaultDpi,
                                        SpecialAction::ShiftDpi,
                                        SpecialAction::CycleProfile,
                                        SpecialAction::NextProfile,
                                        SpecialAction::PrevProfile,
                                    ] {
                                        let target = ButtonBinding::Special(act);
                                        if pill_choice(ui, act.label(lang), *binding == target) {
                                            *binding = target;
                                        }
                                    }
                                });
                            }
                            ButtonActionCategory::Media => {
                                ui.horizontal_wrapped(|ui| {
                                    for (lbl, usage) in [
                                        (lang.pick("Phát / Tạm dừng", "Play / Pause"), 0x00CDu16),
                                        (lang.pick("Bài kế tiếp", "Next Track"), 0x00B5),
                                        (lang.pick("Bài trước", "Prev Track"), 0x00B6),
                                        (lang.pick("Tắt tiếng (Mute)", "Mute"), 0x00E2),
                                        (lang.pick("Tăng âm lượng", "Volume Up"), 0x00E9),
                                        (lang.pick("Giảm âm lượng", "Volume Down"), 0x00EA),
                                    ] {
                                        let target = ButtonBinding::Consumer(usage);
                                        if pill_choice(ui, lbl, *binding == target) {
                                            *binding = target;
                                        }
                                    }
                                });
                            }
                            ButtonActionCategory::Keyboard => {
                                let (mut cur_mods, mut cur_key) = match *binding {
                                    ButtonBinding::Keyboard { mods, key } => (mods, key),
                                    _ => (0u8, 0x04u8),
                                };
                                let mut kb_changed = false;
                                ui.horizontal(|ui| {
                                    let mut ctrl = (cur_mods & 0x01) != 0;
                                    let mut shift = (cur_mods & 0x02) != 0;
                                    let mut alt = (cur_mods & 0x04) != 0;
                                    let mut win = (cur_mods & 0x08) != 0;
                                    if ui.checkbox(&mut ctrl, "Ctrl").changed() {
                                        kb_changed = true;
                                    }
                                    if ui.checkbox(&mut shift, "Shift").changed() {
                                        kb_changed = true;
                                    }
                                    if ui.checkbox(&mut alt, "Alt").changed() {
                                        kb_changed = true;
                                    }
                                    if ui.checkbox(&mut win, "Win").changed() {
                                        kb_changed = true;
                                    }
                                    cur_mods = (ctrl as u8)
                                        | ((shift as u8) << 1)
                                        | ((alt as u8) << 2)
                                        | ((win as u8) << 3);
                                });
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    let sel_key_name = crate::profile::hid_key_name(cur_key);
                                    egui::ComboBox::from_id_salt(("hid_key_pick", p_idx, b))
                                    .selected_text(format!(
                                        "{}: {}",
                                        lang.pick("Phím", "Key"),
                                        sel_key_name
                                    ))
                                    .width(160.0)
                                    .show_ui(ui, |ui| {
                                        for &(code, name) in HID_KEY_CHOICES {
                                            if ui.selectable_value(&mut cur_key, code, name).changed()
                                            {
                                                kb_changed = true;
                                            }
                                        }
                                    });
                                    if ui
                                        .add(
                                            egui::Button::new(sb_text(
                                                lang.pick("Áp dụng phím tắt", "Apply Shortcut"),
                                                12.0,
                                                TEXT_ON_WHITE,
                                            ))
                                            .fill(ACCENT_WHITE)
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .clicked()
                                    {
                                        kb_changed = true;
                                    }
                                });
                                if kb_changed {
                                    *binding = ButtonBinding::Keyboard {
                                        mods: cur_mods,
                                        key: cur_key,
                                    };
                                }
                            }
                        }

                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(lang.pick(
                                "Bảo vệ an toàn: luôn giữ ít nhất 1 nút là Chuột trái trước khi lưu vào chuột.",
                                "Safety note: always keep at least one button mapped to Left Click before saving.",
                            ))
                            .size(11.0)
                            .color(TEXT_MUTED),
                        );
                    });
                });
            });
        });
    }

    fn paint_gpx2_studio_mouse(&mut self, ui: &mut egui::Ui, rect: Rect, p_idx: usize) {
        let painter = ui.painter();
        let cx = rect.center().x + 12.0;
        let cy = rect.center().y;

        // Subtle sculpted GPX Superlight 2 silhouette built with smooth rounded shape + tapered waist
        let body = Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(152.0, 290.0));
        // Outer ambient rim
        painter.rect(
            body.expand(2.0),
            CornerRadius::same(76),
            Color32::from_rgb(18, 18, 22),
            Stroke::new(1.0_f32, BORDER_SUBTLE),
            StrokeKind::Outside,
        );
        // Main obsidian shell
        painter.rect(
            body,
            CornerRadius::same(74),
            Color32::from_rgb(28, 28, 35),
            Stroke::new(1.5_f32, BORDER_STRONG),
            StrokeKind::Inside,
        );

        // Button split & palm arch lines
        painter.line_segment(
            [
                Pos2::new(cx, body.top() + 8.0),
                Pos2::new(cx, body.top() + 122.0),
            ],
            Stroke::new(1.5_f32, Color32::from_rgb(42, 42, 52)),
        );
        painter.line_segment(
            [
                Pos2::new(body.left() + 8.0, body.top() + 124.0),
                Pos2::new(body.right() - 8.0, body.top() + 124.0),
            ],
            Stroke::new(1.2_f32, Color32::from_rgb(38, 38, 48)),
        );

        // Scroll wheel + milled notches
        let wheel = Rect::from_center_size(Pos2::new(cx, body.top() + 62.0), Vec2::new(20.0, 50.0));
        painter.rect(
            wheel,
            CornerRadius::same(10),
            BG_RECESSED,
            Stroke::new(
                1.5_f32,
                if self.selected_button == 2 {
                    ACCENT_BLUE
                } else {
                    BORDER_STRONG
                },
            ),
            StrokeKind::Inside,
        );
        for dy in [-12.0_f32, -4.0, 4.0, 12.0] {
            painter.line_segment(
                [
                    Pos2::new(cx - 5.0, wheel.center().y + dy),
                    Pos2::new(cx + 5.0, wheel.center().y + dy),
                ],
                Stroke::new(1.2_f32, BORDER_STRONG),
            );
        }

        // Subtle Logitech G emblem at palm
        let g_center = Pos2::new(cx, body.bottom() - 64.0);
        painter.circle_stroke(g_center, 15.0, Stroke::new(1.5_f32, BORDER_STRONG));
        painter.circle_filled(g_center, 3.0, ACCENT_BLUE.linear_multiply(0.75));

        // Sculpted side buttons M4 & M5
        let m5_y = cy - 28.0;
        let m4_y = cy + 20.0;
        for (btn_idx, sy) in [(4usize, m5_y), (3usize, m4_y)] {
            let sel = self.selected_button == btn_idx;
            let sr = Rect::from_center_size(Pos2::new(body.left() - 2.0, sy), Vec2::new(8.0, 38.0));
            painter.rect(
                sr,
                CornerRadius::same(4),
                if sel { ACCENT_BLUE } else { BG_CONTROL },
                Stroke::new(1.0_f32, if sel { ACCENT_WHITE } else { BORDER_STRONG }),
                StrokeKind::Outside,
            );
        }

        // 5 interactive hotspots with clean leader lines
        let hotspots: [(usize, Pos2, Pos2, &str); 5] = [
            (
                0,
                Pos2::new(cx - 40.0, body.top() + 56.0),
                Pos2::new(body.left() - 34.0, body.top() + 42.0),
                "1",
            ),
            (
                1,
                Pos2::new(cx + 40.0, body.top() + 56.0),
                Pos2::new(body.right() + 26.0, body.top() + 42.0),
                "2",
            ),
            (
                2,
                Pos2::new(cx, body.top() + 62.0),
                Pos2::new(cx, body.top() - 24.0),
                "3",
            ),
            (
                3,
                Pos2::new(body.left() - 5.0, m4_y),
                Pos2::new(body.left() - 38.0, m4_y + 10.0),
                "4",
            ),
            (
                4,
                Pos2::new(body.left() - 5.0, m5_y),
                Pos2::new(body.left() - 38.0, m5_y - 10.0),
                "5",
            ),
        ];

        for &(btn_idx, anchor, badge_pos, num) in &hotspots {
            let is_sel = self.selected_button == btn_idx;
            painter.line_segment(
                [anchor, badge_pos],
                Stroke::new(1.2_f32, if is_sel { ACCENT_BLUE } else { BORDER_STRONG }),
            );
            painter.circle_filled(anchor, 3.0, if is_sel { ACCENT_BLUE } else { TEXT_MUTED });

            let hit = Rect::from_center_size(badge_pos, Vec2::splat(28.0));
            let resp = ui
                .interact(
                    hit,
                    egui::Id::new(("gpx2_btn", p_idx, btn_idx)),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.clicked() {
                self.selected_button = btn_idx;
            }

            let fill = if is_sel {
                ACCENT_BLUE
            } else if resp.hovered() {
                BG_CONTROL
            } else {
                BG_RECESSED
            };
            let stroke_col = if is_sel {
                ACCENT_WHITE
            } else if resp.hovered() {
                ACCENT_BLUE
            } else {
                BORDER_STRONG
            };
            painter.circle(badge_pos, 12.0, fill, Stroke::new(1.5_f32, stroke_col));
            painter.text(
                badge_pos,
                egui::Align2::CENTER_CENTER,
                num,
                FontId::proportional(12.0),
                TEXT_PRIMARY,
            );
        }
    }

    // =========================================================================
    // VIEW 3: CON LĂN & CHỐNG CUỘN NHẦM (BHOP Hardware Filter + Windows Scroll)
    // =========================================================================
    fn render_view_scroll(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        let lang = self.config.language;

        // Card 1: Hardware Anti-Accidental Scroll / BHOP Filter (0x80E0 + Profile byte 37)
        obsidian_card(ui, 18, |ui| {
            let bhop_state = self
                .draft_profiles
                .iter()
                .find(|p| p.slot == self.selected_slot)
                .and_then(|p| p.bhop_timeout_ms);
            ui.horizontal(|ui| {
                ui.label(sb_text(
                    lang.pick(
                        "CHỐNG CUỘN NHẦM KHI CHƠI GAME (BHOP)",
                        "ANTI-ACCIDENTAL SCROLL FILTER (BHOP)",
                    ),
                    11.5,
                    TEXT_MUTED,
                ));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(ms) = bhop_state {
                        status_pill(
                            ui,
                            &format!("{} • {} ms", lang.pick("Đang bật", "Active"), ms),
                            ACCENT_BLUE,
                            ACCENT_BLUE_DIM,
                        );
                    } else {
                        status_pill(ui, lang.pick("Đang tắt", "Off"), TEXT_MUTED, BG_CONTROL);
                    }
                });
            });
            ui.add_space(12.0);

            if let Some(p_idx) = self
                .draft_profiles
                .iter()
                .position(|p| p.slot == self.selected_slot)
            {
                let mut bhop_enabled = self.draft_profiles[p_idx].bhop_timeout_ms.is_some();
                let mut cur_ms = self.draft_profiles[p_idx].bhop_timeout_ms.unwrap_or(200);
                let mut changed_live = false;

                setting_row(
                    ui,
                    &format!(
                        "{} P{})",
                        lang.pick(
                            "Lọc nấc cuộn vô tình (Chế độ",
                            "Filter accidental scroll ticks (Profile",
                        ),
                        self.selected_slot
                    ),
                    lang.pick(
                        "Bỏ qua nấc cuộn đơn vô tình khi cầm hoặc nhấc chuột (hữu ích khi gán nhảy vào con lăn trong CS2 / Valorant). Chỉ nhận cuộn khi có nấc thứ hai trong khoảng thời gian đã chọn.",
                        "Ignores accidental single scroll ticks while gripping or lifting the mouse (useful for jump-on-scroll in CS2 / Valorant). Registers scrolling only when a second tick arrives within the timeout.",
                    ),
                    |ui| {
                        if toggle_switch(ui, &mut bhop_enabled) {
                            if bhop_enabled {
                                self.draft_profiles[p_idx].bhop_timeout_ms = Some(cur_ms);
                            } else {
                                self.draft_profiles[p_idx].bhop_timeout_ms = None;
                            }
                            changed_live = true;
                        }
                    },
                );

                if bhop_enabled {
                    ui.add_space(12.0);
                    Frame::new()
                        .fill(BG_RECESSED)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(sb_text(
                                    lang.pick(
                                        "Thời gian chờ nấc cuộn thứ hai",
                                        "Second-tick confirmation window",
                                    ),
                                    12.5,
                                    TEXT_PRIMARY,
                                ));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(format!("{} ms", cur_ms))
                                            .monospace()
                                            .strong()
                                            .size(13.0)
                                            .color(ACCENT_BLUE),
                                    );
                                });
                            });
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                for &ms in &[100u16, 200, 300, 400, 500, 600, 800, 1000] {
                                    if pill_choice(ui, &format!("{} ms", ms), cur_ms == ms) {
                                        cur_ms = ms;
                                        self.draft_profiles[p_idx].bhop_timeout_ms = Some(ms);
                                        changed_live = true;
                                    }
                                }
                            });
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(lang.pick(
                                    "Nhấn 'Lưu vào chuột' ở góc trên phải để lưu cứng cài đặt này vào bộ nhớ chuột.",
                                    "Click 'Save to mouse' at the top right to save this setting to onboard memory.",
                                ))
                                .size(11.0)
                                .color(TEXT_MUTED),
                            );
                        });
                }

                // If mouse is currently in Software/Host mode, also apply live immediately
                if changed_live
                    && self.snapshot.connected
                    && self.snapshot.supports_bhop
                    && !self.snapshot.onboard_mode
                    && !self.busy
                {
                    actions.push(UiOutputAction::Hw(HwCommand::SetLiveBhop(
                        self.draft_profiles[p_idx].bhop_timeout_ms,
                    )));
                }
            } else {
                ui.label(
                    RichText::new(lang.pick(
                        "Kết nối chuột để bật/tắt tính năng Chống cuộn nhầm (BHOP) lưu trong từng chế độ của chuột.",
                        "Connect a mouse to configure per-profile BHOP scroll filtering.",
                    ))
                    .size(12.0)
                    .color(TEXT_MUTED),
                );
            }
        });

        ui.add_space(14.0);

        // Card 2: Windows Scroll Speed (Live OS setting via Win32 SystemParametersInfoW)
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text(
                lang.pick("TỐC ĐỘ CUỘN CON LĂN TRÊN WINDOWS", "WINDOWS SCROLL SPEED"),
                11.5,
                TEXT_MUTED,
            ));
            ui.add_space(12.0);

            let is_page = self.win_scroll_lines == win32::WHEEL_PAGESCROLL;
            let mut mode_idx = if is_page { 1 } else { 0 };
            let scroll_modes = if lang == Language::En {
                ["Line Scroll", "Page Scroll"]
            } else {
                ["Cuộn theo dòng", "Cuộn cả trang"]
            };

            setting_row(
                ui,
                lang.pick("Kiểu cuộn con lăn", "Scroll behavior"),
                lang.pick(
                    "Áp dụng ngay lập tức cho trình duyệt, tài liệu và toàn bộ ứng dụng trên Windows",
                    "Applies immediately across browsers, documents, and all Windows apps",
                ),
                |ui| {
                    if segmented_control_compact(ui, &scroll_modes, &mut mode_idx, 116.0) {
                        let next = if mode_idx == 1 {
                            win32::WHEEL_PAGESCROLL
                        } else {
                            3
                        };
                        match win32::set_windows_scroll_lines_lang(next, lang) {
                            Ok(()) => {
                                self.win_scroll_lines = next;
                                self.set_toast(
                                    false,
                                    if mode_idx == 1 {
                                        lang.pick(
                                            "Đã bật cuộn từng trang trên Windows",
                                            "Enabled Windows page scrolling",
                                        )
                                        .into()
                                    } else {
                                        lang.pick(
                                            "Đã chuyển về cuộn 3 dòng mỗi nấc trên Windows",
                                            "Reset Windows scroll to 3 lines per notch",
                                        )
                                        .into()
                                    },
                                );
                            }
                            Err(e) => self.set_toast(true, e),
                        }
                    }
                },
            );

            if !is_page {
                ui.add_space(12.0);
                Frame::new()
                    .fill(BG_RECESSED)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let mut lines = self.win_scroll_lines.clamp(1, 20);
                        let mut apply_lines = false;

                        ui.horizontal(|ui| {
                            ui.label(sb_text(
                                lang.pick("Số dòng cuộn mỗi nấc", "Lines per notch"),
                                12.5,
                                TEXT_PRIMARY,
                            ));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.allocate_ui_with_layout(
                                    Vec2::new(140.0, 26.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("-")
                                                        .size(13.0)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .fill(BG_CONTROL)
                                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(30.0, 26.0)),
                                            )
                                            .clicked()
                                            && lines > 1
                                        {
                                            lines -= 1;
                                            apply_lines = true;
                                        }

                                        ui.label(
                                            RichText::new(format!(
                                                "{} {}",
                                                lines,
                                                if lines == 1 {
                                                    lang.pick("dòng", "line")
                                                } else {
                                                    lang.pick("dòng", "lines")
                                                }
                                            ))
                                            .monospace()
                                            .strong()
                                            .size(13.0)
                                            .color(ACCENT_BLUE),
                                        );

                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("+")
                                                        .size(13.0)
                                                        .color(TEXT_PRIMARY),
                                                )
                                                .fill(BG_CONTROL)
                                                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(Vec2::new(30.0, 26.0)),
                                            )
                                            .clicked()
                                            && lines < 20
                                        {
                                            lines += 1;
                                            apply_lines = true;
                                        }
                                    },
                                );
                            });
                        });

                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.label(
                                RichText::new(lang.pick("Chọn nhanh:", "Presets:"))
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                            );
                            for &preset in &[1u32, 3, 5, 6, 8, 10, 12] {
                                let lbl = if preset == 3 {
                                    lang.pick("3 (Mặc định)", "3 (Default)").to_string()
                                } else if preset == 1 {
                                    lang.pick("1 dòng", "1 line").to_string()
                                } else {
                                    format!("{} {}", preset, lang.pick("dòng", "lines"))
                                };
                                if pill_choice(ui, &lbl, lines == preset) {
                                    lines = preset;
                                    apply_lines = true;
                                }
                            }
                        });

                        if apply_lines {
                            match win32::set_windows_scroll_lines_lang(lines, lang) {
                                Ok(()) => {
                                    self.win_scroll_lines = lines;
                                    self.set_toast(
                                        false,
                                        if lang == Language::En {
                                            format!(
                                                "Set Windows scroll speed: {} lines / notch",
                                                lines
                                            )
                                        } else {
                                            format!(
                                                "Đã đặt tốc độ cuộn Windows: {} dòng / nấc",
                                                lines
                                            )
                                        },
                                    );
                                }
                                Err(e) => self.set_toast(true, e),
                            }
                        }
                    });
            }
        });

        ui.add_space(14.0);

        // Card 3: Quick Middle Click (Scroll Wheel Press) Action
        if let Some(p_idx) = self
            .draft_profiles
            .iter()
            .position(|p| p.slot == self.selected_slot)
        {
            obsidian_card(ui, 18, |ui| {
                ui.horizontal(|ui| {
                    ui.label(sb_text(
                        lang.pick(
                            "NÚT NHẤN CON LĂN (CHUỘT GIỮA)",
                            "MIDDLE CLICK (SCROLL WHEEL PRESS)",
                        ),
                        11.5,
                        TEXT_MUTED,
                    ));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(
                                        lang.pick("Tùy chỉnh đầy đủ →", "Full mapping →"),
                                    )
                                    .size(11.5)
                                    .color(ACCENT_BLUE),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            self.selected_button = 2;
                            self.active_tab = ActiveTab::Buttons;
                        }
                    });
                });
                ui.add_space(8.0);
                let cur_lbl = self.draft_profiles[p_idx].buttons[2].label(lang);
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        lang.pick("Chức năng hiện tại", "Current action"),
                        cur_lbl
                    ))
                    .size(12.5)
                    .color(TEXT_PRIMARY),
                );
                ui.add_space(10.0);
                let binding = &mut self.draft_profiles[p_idx].buttons[2];
                ui.horizontal_wrapped(|ui| {
                    for (lbl, target) in [
                        (
                            lang.pick("Chuột giữa (Mặc định)", "Middle Click (Default)"),
                            ButtonBinding::MIDDLE_CLICK,
                        ),
                        (
                            lang.pick("Phát / Tạm dừng", "Play / Pause"),
                            ButtonBinding::Consumer(0x00CD),
                        ),
                        (
                            lang.pick("Tắt tiếng (Mute)", "Mute"),
                            ButtonBinding::Consumer(0x00E2),
                        ),
                        (
                            lang.pick("Chuyển vòng DPI", "Cycle DPI"),
                            ButtonBinding::Special(SpecialAction::CycleDpi),
                        ),
                        (
                            lang.pick("Tắt nút", "Disable"),
                            ButtonBinding::Special(SpecialAction::Disabled),
                        ),
                    ] {
                        if pill_choice(ui, lbl, *binding == target) {
                            *binding = target;
                        }
                    }
                });
            });
        }
    }

    // =========================================================================
    // VIEW 4: THIẾT BỊ & HỆ THỐNG (Gaming Surface, Onboard, Sleep, Tray, Backup)
    // =========================================================================
    fn render_view_device_system(&mut self, ui: &mut egui::Ui, actions: &mut Vec<UiOutputAction>) {
        let lang = self.config.language;

        // Card 1: Sensor Surface Mode, LIGHTFORCE info, Onboard Memory & Sleep
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text(
                lang.pick("CẢM BIẾN & PHẦN CỨNG CHUỘT", "SENSOR & MOUSE HARDWARE"),
                11.5,
                TEXT_MUTED,
            ));
            ui.add_space(12.0);

            if let Some(surface_mode) = self.snapshot.surface_mode {
                let surface_labels = if lang == Language::En {
                    ["Auto", "On", "Off"]
                } else {
                    ["Tự động", "Bật", "Tắt"]
                };
                setting_row(
                    ui,
                    lang.pick(
                        "Chế độ bề mặt di chuột (Gaming Surface)",
                        "Gaming Surface Mode",
                    ),
                    lang.pick(
                        "Tối ưu mắt đọc theo bề mặt lót chuột (vải, nhựa cứng hoặc kính) — áp dụng ngay lập tức",
                        "Optimize optical tracking for your mousepad surface (cloth, hard, or glass) — applies immediately",
                    ),
                    |ui| {
                        let mut cur = match surface_mode {
                            SurfaceMode::Auto => 0,
                            SurfaceMode::On => 1,
                            SurfaceMode::Off => 2,
                        };
                        if segmented_control_compact(ui, &surface_labels, &mut cur, 68.0)
                            && !self.busy
                        {
                            let target = match cur {
                                0 => SurfaceMode::Auto,
                                1 => SurfaceMode::On,
                                _ => SurfaceMode::Off,
                            };
                            actions.push(UiOutputAction::Hw(HwCommand::SetSurfaceMode(target)));
                        }
                    },
                );

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
            }

            if let Some(lf_mode) = self.snapshot.lightforce_mode {
                let lf_labels = [
                    LightforceMode::OpticalOnly.short_label(lang),
                    LightforceMode::Hybrid.short_label(lang),
                ];
                setting_row(
                    ui,
                    lang.pick("Công tắc quang-cơ LIGHTFORCE", "LIGHTFORCE Hybrid Switches"),
                    lang.pick(
                        "Chỉ quang học cho độ trễ nhấn thấp nhất khi chơi game; Chế độ Lai tối ưu thời lượng pin — áp dụng ngay lập tức",
                        "Optical Only delivers the lowest click latency for gaming; Hybrid optimizes battery life — applies immediately",
                    ),
                    |ui| {
                        let mut cur = match lf_mode {
                            LightforceMode::OpticalOnly => 0,
                            LightforceMode::Hybrid => 1,
                        };
                        if segmented_control_compact(ui, &lf_labels, &mut cur, 108.0)
                            && !self.busy
                        {
                            let target = if cur == 0 {
                                LightforceMode::OpticalOnly
                            } else {
                                LightforceMode::Hybrid
                            };
                            actions.push(UiOutputAction::Hw(HwCommand::SetLightforceMode(target)));
                        }
                    },
                );

                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
            }

            setting_row(
                ui,
                lang.pick("Lưu cấu hình trong bộ nhớ chuột", "Onboard Memory Mode"),
                lang.pick(
                    "Chuột tự nhớ DPI, tần số phản hồi, chống cuộn nhầm và phím bấm — tắt app vẫn giữ nguyên",
                    "Store DPI, polling rate, BHOP filter, and buttons inside mouse memory — persists when app closes",
                ),
                |ui| {
                    let mut oob = self.snapshot.onboard_mode;
                    if toggle_switch(ui, &mut oob) && !self.busy {
                        actions.push(UiOutputAction::Hw(HwCommand::SetOnboardMode(oob)));
                    }
                },
            );

            if let Some(p_idx) = self
                .draft_profiles
                .iter()
                .position(|p| p.slot == self.selected_slot)
            {
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(10.0);
                let prof = &mut self.draft_profiles[p_idx];
                setting_row(
                    ui,
                    &format!(
                        "{} P{})",
                        lang.pick(
                            "Tự nghỉ tiết kiệm pin (Chế độ",
                            "Auto power-saving sleep (Profile",
                        ),
                        prof.slot
                    ),
                    lang.pick(
                        "Tự giảm công suất hoặc vào chế độ ngủ sâu khi không di chuyển chuột",
                        "Reduce wireless power or enter deep sleep after idle time",
                    ),
                    |ui| {
                        ui.allocate_ui_with_layout(
                            Vec2::new(268.0, 28.0),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.label(
                                    RichText::new(lang.pick("Nghỉ nhẹ:", "Light:"))
                                        .size(12.0)
                                        .color(TEXT_SECONDARY),
                                );
                                if ui
                                    .add(
                                        egui::DragValue::new(&mut prof.power_save_sec)
                                            .range(10..=1800)
                                            .speed(5)
                                            .suffix(" s"),
                                    )
                                    .changed()
                                    && prof.power_off_sec < prof.power_save_sec.max(30)
                                {
                                    prof.power_off_sec = prof.power_save_sec.max(30);
                                }
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(lang.pick("Ngủ sâu:", "Deep:"))
                                        .size(12.0)
                                        .color(TEXT_SECONDARY),
                                );
                                let min_deep = prof.power_save_sec.max(30);
                                ui.add(
                                    egui::DragValue::new(&mut prof.power_off_sec)
                                        .range(min_deep..=3600)
                                        .speed(10)
                                        .suffix(" s"),
                                );
                            },
                        );
                    },
                );
            }
        });

        ui.add_space(14.0);

        // Card 2: Language, System Tray & Windows Startup
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text(
                lang.pick("KHAY HỆ THỐNG & WINDOWS", "SYSTEM TRAY & WINDOWS"),
                11.5,
                TEXT_MUTED,
            ));
            ui.add_space(12.0);

            let mut next_lang: Option<Language> = None;
            setting_row(
                ui,
                lang.pick("Ngôn ngữ giao diện", "Interface Language"),
                lang.pick(
                    "Chuyển đổi ngay lập tức giữa Tiếng Việt và Tiếng Anh (lưu tự động)",
                    "Switch instantaneously between Vietnamese and English (saved automatically)",
                ),
                |ui| {
                    let mut lang_idx = match lang {
                        Language::Vi => 0,
                        Language::En => 1,
                    };
                    if segmented_control_compact(
                        ui,
                        &["Tiếng Việt", "English"],
                        &mut lang_idx,
                        96.0,
                    ) {
                        next_lang = Some(if lang_idx == 1 {
                            Language::En
                        } else {
                            Language::Vi
                        });
                    }
                },
            );
            if let Some(nl) = next_lang {
                self.set_language(nl, actions);
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            setting_row(
                ui,
                lang.pick(
                    "Thu gọn xuống khay hệ thống khi đóng cửa sổ",
                    "Minimize to system tray when closing window",
                ),
                lang.pick(
                    "Hiển thị % pin trực tiếp trên thanh Taskbar, không tốn CPU/GPU khi ẩn cửa sổ",
                    "Show live battery % on the Taskbar with 0% CPU/GPU usage while hidden",
                ),
                |ui| {
                    let mut min_tray = self.config.minimize_to_tray;
                    if toggle_switch(ui, &mut min_tray) {
                        self.config.minimize_to_tray = min_tray;
                        let _ = config::save_config(&self.config);
                    }
                },
            );

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            setting_row(
                ui,
                lang.pick("Khởi động cùng Windows", "Launch at Windows startup"),
                lang.pick(
                    "Tự động chạy thu gọn ở khay hệ thống khi bật máy tính",
                    "Automatically start minimized in the system tray when logging in",
                ),
                |ui| {
                    let mut auto = self.autostart_enabled;
                    if toggle_switch(ui, &mut auto) {
                        match win32::set_autostart_lang(auto, lang) {
                            Ok(()) => {
                                self.autostart_enabled = auto;
                                self.set_toast(
                                    false,
                                    if auto {
                                        lang.pick(
                                            "Đã bật khởi động cùng Windows",
                                            "Enabled Windows startup launch",
                                        )
                                        .into()
                                    } else {
                                        lang.pick(
                                            "Đã tắt khởi động cùng Windows",
                                            "Disabled Windows startup launch",
                                        )
                                        .into()
                                    },
                                );
                            }
                            Err(e) => self.set_toast(true, e),
                        }
                    }
                },
            );
        });

        ui.add_space(14.0);

        // Card 3: Backup, Export/Import & Technical Info
        obsidian_card(ui, 18, |ui| {
            ui.label(sb_text(
                lang.pick("SAO LƯU & KHÔI PHỤC", "BACKUP & RESTORE"),
                11.5,
                TEXT_MUTED,
            ));
            ui.add_space(10.0);

            if let Some(bpath) = &self.snapshot.factory_backup_path {
                ui.label(
                    RichText::new(format!(
                        "{}: {}",
                        lang.pick(
                            "Bản sao lưu gốc đã lưu an toàn tại",
                            "Factory backup safely saved at",
                        ),
                        config::display_safe_path(bpath)
                    ))
                    .size(11.5)
                    .color(STATUS_GREEN),
                );
                ui.add_space(8.0);
            }

            let export_path = config::app_data_dir()
                .join("profiles")
                .join(format!("profile_{}.json", self.selected_slot));

            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(
                        !self.draft_profiles.is_empty(),
                        egui::Button::new(
                            RichText::new(lang.pick(
                                "Xuất cấu hình (.json)",
                                "Export Profile (.json)",
                            ))
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(146.0, 32.0)),
                    )
                    .clicked()
                {
                    if let Some(prof) = self
                        .draft_profiles
                        .iter()
                        .find(|p| p.slot == self.selected_slot)
                    {
                        let idx = (self.selected_slot as usize).saturating_sub(1).min(4);
                        match config::export_profile_to_file_lang(
                            &export_path,
                            &self.config.profile_names[idx],
                            prof,
                            lang,
                        ) {
                            Ok(()) => self.set_toast(
                                false,
                                format!(
                                    "{} {}",
                                    lang.pick("Đã xuất cấu hình ra", "Exported profile to"),
                                    config::display_safe_path(&export_path)
                                ),
                            ),
                            Err(e) => self.set_toast(true, e),
                        }
                    }
                }

                if ui
                    .add_enabled(
                        export_path.exists() && !self.draft_profiles.is_empty(),
                        egui::Button::new(
                            RichText::new(lang.pick(
                                "Nhập cấu hình (.json)",
                                "Import Profile (.json)",
                            ))
                            .size(12.0)
                            .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(146.0, 32.0)),
                    )
                    .clicked()
                {
                    match config::import_profile_from_file_lang(&export_path, lang) {
                        Ok(mut imp) => {
                            imp.profile.sanitize(&self.snapshot.dpi_ranges);
                            if let Some(target) = self
                                .draft_profiles
                                .iter_mut()
                                .find(|p| p.slot == self.selected_slot)
                            {
                                let orig_raw = target.raw.clone();
                                let slot = target.slot;
                                *target = imp.profile;
                                target.slot = slot;
                                if orig_raw.len() >= crate::profile::DEFAULT_SECTOR_SIZE {
                                    target.raw = orig_raw;
                                }
                                let idx = (slot as usize).saturating_sub(1).min(4);
                                let clean_name: String =
                                    imp.name.trim().chars().take(24).collect();
                                if !clean_name.is_empty() {
                                    self.config.profile_names[idx] = clean_name;
                                }
                                let _ = config::save_config(&self.config);
                                actions.push(UiOutputAction::SyncTray);
                                self.set_toast(
                                    false,
                                    lang.pick(
                                        "Đã nhập cấu hình từ tệp JSON (nhấn Lưu vào chuột để áp dụng)",
                                        "Imported JSON profile (click Save to mouse to apply)",
                                    )
                                    .into(),
                                );
                            }
                        }
                        Err(e) => self.set_toast(true, e),
                    }
                }

                if ui
                    .add_enabled(
                        self.snapshot.rom_profile_raw.is_some() && !self.draft_profiles.is_empty(),
                        egui::Button::new(
                            RichText::new(lang.pick("Đặt lại mặc định", "Reset Defaults"))
                                .size(12.0)
                                .color(TEXT_PRIMARY),
                        )
                        .fill(BG_CONTROL)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(136.0, 32.0)),
                    )
                    .clicked()
                {
                    if let Some(rom) = self.snapshot.rom_profile_raw.clone() {
                        if let Ok(mut fp) = OnboardProfile::from_bytes(self.selected_slot, rom) {
                            fp.slot = self.selected_slot;
                            if let Some(target) = self
                                .draft_profiles
                                .iter_mut()
                                .find(|p| p.slot == self.selected_slot)
                            {
                                *target = fp;
                                self.set_toast(
                                    false,
                                    if lang == Language::En {
                                        format!(
                                            "Reset Profile P{} to factory defaults (click Save to mouse to apply)",
                                            self.selected_slot
                                        )
                                    } else {
                                        format!(
                                            "Đã đặt lại mặc định cho Chế độ P{} (nhấn Lưu vào chuột để áp dụng)",
                                            self.selected_slot
                                        )
                                    },
                                );
                            }
                        }
                    }
                }

                if self.confirm_restore_factory.is_some() {
                    if ui
                        .add_enabled(
                            !self.busy && self.snapshot.factory_backup_path.is_some(),
                            egui::Button::new(sb_text(
                                lang.pick("Xác nhận khôi phục?", "Confirm restore?"),
                                12.0,
                                TEXT_PRIMARY,
                            ))
                            .fill(STATUS_RED)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(152.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.confirm_restore_factory = None;
                        actions.push(UiOutputAction::Hw(HwCommand::RestoreFactoryAll));
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(lang.pick("Hủy", "Cancel"))
                                    .size(12.0)
                                    .color(TEXT_SECONDARY),
                            )
                            .fill(BG_CONTROL)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(7))
                            .min_size(Vec2::new(56.0, 32.0)),
                        )
                        .clicked()
                    {
                        self.confirm_restore_factory = None;
                    }
                } else if ui
                    .add_enabled(
                        !self.busy && self.snapshot.factory_backup_path.is_some(),
                        egui::Button::new(
                            RichText::new(lang.pick(
                                "Khôi phục bản sao lưu gốc",
                                "Restore Factory Backup",
                            ))
                            .size(12.0)
                            .color(STATUS_AMBER),
                        )
                        .fill(STATUS_AMBER_DIM)
                        .stroke(Stroke::new(1.0_f32, STATUS_AMBER.linear_multiply(0.5)))
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(172.0, 32.0)),
                    )
                    .clicked()
                {
                    self.confirm_restore_factory = Some(Instant::now());
                }
            });

            ui.add_space(10.0);
            ui.collapsing(
                lang.pick("Thông tin kỹ thuật (Nâng cao)", "Technical Diagnostics (Advanced)"),
                |ui| {
                    ui.label(
                        RichText::new(if lang == Language::En {
                            format!(
                                "Device: {} ({}) | Unit ID: {} | USB PID: 0x{:04X} | Wireless PID: 0x{:04X}",
                                self.snapshot.display_name,
                                self.snapshot.raw_name,
                                self.snapshot.unit_id,
                                self.snapshot.wired_pid,
                                self.snapshot.wireless_pid
                            )
                        } else {
                            format!(
                                "Thiết bị: {} ({}) | Mã thiết bị: {} | USB PID: 0x{:04X} | Wireless PID: 0x{:04X}",
                                self.snapshot.display_name,
                                self.snapshot.raw_name,
                                self.snapshot.unit_id,
                                self.snapshot.wired_pid,
                                self.snapshot.wireless_pid
                            )
                        })
                        .monospace()
                        .size(11.0)
                        .color(TEXT_MUTED),
                    );
                    ui.label(
                        RichText::new(format!(
                            "Firmware: {} | HID++ v{}.{} | Features: {} | Transport PID: 0x{:04X}",
                            self.snapshot.fw_label,
                            self.snapshot.protocol_major,
                            self.snapshot.protocol_minor,
                            self.snapshot.feature_count,
                            self.snapshot.transport_pid
                        ))
                        .monospace()
                        .size(11.0)
                        .color(TEXT_MUTED),
                    );
                    if let Some((s0, s1)) = self.snapshot.mode_status_raw {
                        let (c0, c1) = self.snapshot.mode_config_raw.unwrap_or((0, 0));
                        ui.label(
                            RichText::new(format!(
                                "ModeStatus (0x8090): surface={:?} lightforce={:?} | status=({:02X}, {:02X}) cfg=({:02X}, {:02X}) | BHOP (0x80E0): live={:?}",
                                self.snapshot.surface_mode,
                                self.snapshot.lightforce_mode,
                                s0,
                                s1,
                                c0,
                                c1,
                                self.snapshot.live_bhop_timeout_ms
                            ))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                        );
                    }
                    if !self.snapshot.sector_crcs.is_empty() {
                        let crc_str: Vec<String> = self
                            .snapshot
                            .sector_crcs
                            .iter()
                            .map(|(sec, crc, ok)| {
                                format!(
                                    "0x{:04X}:0x{:04X}({})",
                                    sec,
                                    crc,
                                    if *ok { "OK" } else { "BAD" }
                                )
                            })
                            .collect();
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                lang.pick("CRC16 bộ nhớ", "Memory CRC16"),
                                crc_str.join("  ")
                            ))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                        );
                    }
                },
            );
        });
    }

    // =========================================================================
    // FOOTER STATUS STRIP
    // =========================================================================
    fn render_footer(
        &mut self,
        ui: &mut egui::Ui,
        is_dirty: bool,
        actions: &mut Vec<UiOutputAction>,
    ) {
        let lang = self.config.language;
        ui.horizontal(|ui| {
            if let Some((is_err, msg, _)) = &self.toast {
                let col = if *is_err { STATUS_RED } else { STATUS_GREEN };
                ui.label(sb_text(msg, 12.0, col));
            } else if is_dirty {
                ui.label(
                    RichText::new(lang.pick(
                        "Bạn có thay đổi chưa lưu — nhấn 'Lưu vào chuột' ở góc trên phải để áp dụng.",
                        "You have unsaved changes — click 'Save to mouse' in the top-right corner to apply.",
                    ))
                    .size(11.5)
                    .color(STATUS_AMBER),
                );
            } else {
                ui.label(
                    RichText::new(lang.pick(
                        "LogiLite • Kết nối trực tiếp • Không chạy dịch vụ nền",
                        "LogiLite • Direct HID++ Connection • Zero Background Services",
                    ))
                    .size(11.0)
                    .color(TEXT_MUTED),
                );
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(lang.pick("Thoát hẳn", "Quit App"))
                                .size(11.5)
                                .color(STATUS_RED),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, STATUS_RED.linear_multiply(0.45)))
                        .corner_radius(CornerRadius::same(6)),
                    )
                    .clicked()
                {
                    actions.push(UiOutputAction::QuitApp);
                }
            });
        });
    }
}

// =============================================================================
// REUSABLE OBSIDIAN STUDIO WIDGETS & HELPERS
// =============================================================================

fn sb_text(s: &str, size: f32, color: Color32) -> RichText {
    RichText::new(s)
        .family(FontFamily::Name("semibold".into()))
        .size(size)
        .color(color)
}

fn obsidian_card<R>(ui: &mut egui::Ui, pad: i8, add_contents: impl FnOnce(&mut egui::Ui) -> R) {
    Frame::new()
        .fill(BG_SURFACE)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(pad))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        });
}

fn status_pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    Frame::new()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.45)))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(sb_text(text, 11.0, fg));
        });
}

fn setting_row(
    ui: &mut egui::Ui,
    title: &str,
    subtitle: &str,
    right_ctrl: impl FnOnce(&mut egui::Ui),
) {
    let row_w = ui.available_width();
    let text_max_w = (row_w - 284.0).max(220.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_max_width(text_max_w);
            ui.label(sb_text(title, 13.0, TEXT_PRIMARY));
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(RichText::new(subtitle).size(11.5).color(TEXT_SECONDARY)).wrap(),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            right_ctrl(ui);
        });
    });
}

fn pill_choice(ui: &mut egui::Ui, label: &str, selected: bool) -> bool {
    ui.add(
        egui::Button::new(if selected {
            sb_text(label, 12.0, TEXT_ON_WHITE)
        } else {
            RichText::new(label).size(12.0).color(TEXT_PRIMARY)
        })
        .fill(if selected { ACCENT_WHITE } else { BG_CONTROL })
        .stroke(Stroke::new(
            1.0_f32,
            if selected {
                ACCENT_WHITE
            } else {
                BORDER_SUBTLE
            },
        ))
        .corner_radius(CornerRadius::same(6))
        .min_size(Vec2::new(72.0, 30.0)),
    )
    .clicked()
}

/// Compact right-aligned segmented control that tightly hugs its buttons in LTR order.
fn segmented_control_compact(
    ui: &mut egui::Ui,
    labels: &[&str],
    selected: &mut usize,
    item_w: f32,
) -> bool {
    let mut changed = false;
    let n = labels.len().max(1) as f32;
    let inner_w = n * item_w + (n - 1.0) * 4.0;
    Frame::new()
        .fill(BG_RECESSED)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(inner_w, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (i, &lbl) in labels.iter().enumerate() {
                        let is_act = *selected == i;
                        let fill = if is_act {
                            ACCENT_WHITE
                        } else {
                            Color32::TRANSPARENT
                        };
                        let fg = if is_act {
                            TEXT_ON_WHITE
                        } else {
                            TEXT_SECONDARY
                        };
                        let btn = egui::Button::new(if is_act {
                            sb_text(lbl, 12.0, fg)
                        } else {
                            RichText::new(lbl).size(12.0).color(fg)
                        })
                        .fill(fill)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(Vec2::new(item_w, 28.0));
                        if ui
                            .add(btn)
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                            && !is_act
                        {
                            *selected = i;
                            changed = true;
                        }
                    }
                },
            );
        });
    changed
}

/// Recessed segmented control pill bar matching the Figma `SegmentedControl` token spec.
/// Always forces Left-to-Right layout internally so items never reverse inside `right_to_left` rows.
fn segmented_control(
    ui: &mut egui::Ui,
    labels: &[&str],
    selected: &mut usize,
    enabled_mask: Option<u16>,
    stretch_full: bool,
) -> bool {
    let mut changed = false;
    Frame::new()
        .fill(BG_RECESSED)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            let n = labels.len().max(1) as f32;
            let avail = ui.available_width();
            let stretch = stretch_full && avail > n * 48.0 && n >= 2.0;
            let item_w = if stretch {
                ((avail - (n - 1.0) * 4.0) / n).floor().max(36.0)
            } else {
                0.0
            };

            ui.with_layout(Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, &lbl) in labels.iter().enumerate() {
                    let is_en = enabled_mask.map(|m| (m & (1u16 << i)) != 0).unwrap_or(true);
                    let is_act = *selected == i;
                    let fill = if is_act {
                        ACCENT_WHITE
                    } else {
                        Color32::TRANSPARENT
                    };
                    let fg = if is_act {
                        TEXT_ON_WHITE
                    } else if is_en {
                        TEXT_SECONDARY
                    } else {
                        TEXT_MUTED
                    };
                    let mut btn = egui::Button::new(if is_act {
                        sb_text(lbl, 12.0, fg)
                    } else {
                        RichText::new(lbl).size(12.0).color(fg)
                    })
                    .fill(fill)
                    .stroke(Stroke::NONE)
                    .corner_radius(CornerRadius::same(6));
                    if stretch {
                        btn = btn.min_size(Vec2::new(item_w, 28.0));
                    } else {
                        btn = btn.min_size(Vec2::new(68.0, 28.0));
                    }
                    if ui
                        .add_enabled(is_en, btn)
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .clicked()
                        && !is_act
                    {
                        *selected = i;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Custom-painted 38x20 pill toggle switch.
fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let size = Vec2::new(38.0, 20.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let clicked = resp.clicked();
    if clicked {
        *on = !*on;
    }

    let bg = if *on { ACCENT_BLUE } else { BG_CONTROL };
    let border = if resp.hovered() || *on {
        ACCENT_BLUE
    } else {
        BORDER_STRONG
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(10),
        bg,
        Stroke::new(1.0_f32, border),
        StrokeKind::Inside,
    );

    let thumb_x = if *on {
        rect.right() - 10.0
    } else {
        rect.left() + 10.0
    };
    ui.painter()
        .circle_filled(Pos2::new(thumb_x, rect.center().y), 7.0, TEXT_PRIMARY);
    clicked
}

/// Custom-painted logarithmic DPI slider snapped to hardware step sizes.
fn precision_dpi_slider(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash,
    axis_label: Option<&str>,
    dpi: &mut u16,
    ranges: &[DpiRange],
) -> bool {
    let min_dpi = ranges.first().map(|r| r.min).unwrap_or(100).max(50);
    let max_dpi = ranges
        .last()
        .map(|r| r.max)
        .unwrap_or(44000)
        .max(min_dpi + 1);
    let mut changed = false;
    if let Some(lbl) = axis_label {
        ui.horizontal(|ui| {
            ui.label(sb_text(lbl, 11.5, TEXT_SECONDARY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut val = *dpi;
                let step = dpi_step_at(val, ranges);
                if ui
                    .add(
                        egui::DragValue::new(&mut val)
                            .range(min_dpi..=max_dpi)
                            .speed(step.max(5) as f64)
                            .suffix(" DPI"),
                    )
                    .changed()
                {
                    let snapped = snap_dpi(val, ranges);
                    if snapped != *dpi {
                        *dpi = snapped;
                        changed = true;
                    }
                }
            });
        });
        ui.add_space(4.0);
    }

    let min_log = (min_dpi as f32).ln();
    let max_log = (max_dpi as f32).ln();

    let (track_wrap, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 22.0), Sense::hover());
    let resp = ui
        .interact(
            track_wrap,
            ui.make_persistent_id(id_salt),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::Grab);

    let track_rect = Rect::from_center_size(
        track_wrap.center(),
        Vec2::new((track_wrap.width() - 16.0).max(40.0), 6.0),
    );

    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - track_rect.left()) / track_rect.width()).clamp(0.0, 1.0);
            let raw = (min_log + t * (max_log - min_log)).exp().round() as u16;
            let snapped = snap_dpi(raw, ranges);
            if snapped != *dpi {
                *dpi = snapped;
                changed = true;
            }
        }
    }

    let t = (((*dpi as f32).clamp(min_dpi as f32, max_dpi as f32).ln() - min_log)
        / (max_log - min_log))
        .clamp(0.0, 1.0);
    let handle_x = track_rect.left() + t * track_rect.width();

    let painter = ui.painter();
    painter.rect_filled(track_rect, CornerRadius::same(3), BG_CONTROL);
    let fill_rect = Rect::from_min_max(track_rect.min, Pos2::new(handle_x, track_rect.max.y));
    painter.rect_filled(fill_rect, CornerRadius::same(3), ACCENT_BLUE);

    let handle_center = Pos2::new(handle_x, track_rect.center().y);
    painter.circle(
        handle_center,
        if resp.hovered() || resp.dragged() {
            8.5
        } else {
            7.5
        },
        ACCENT_WHITE,
        Stroke::new(2.0_f32, ACCENT_BLUE),
    );

    // Scale labels underneath placed at exact logarithmic coordinates
    let (tick_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 16.0), Sense::hover());
    let mut ticks: Vec<u16> = vec![min_dpi];
    for candidate in [400u16, 800, 1600, 3200, 10000, 20000] {
        if candidate > min_dpi && candidate < max_dpi {
            ticks.push(candidate);
        }
    }
    ticks.push(max_dpi);
    for val in ticks {
        let tf = (((val as f32).ln() - min_log) / (max_log - min_log)).clamp(0.0, 1.0);
        let tx = track_rect.left() + tf * track_rect.width();
        let align = if val <= min_dpi {
            egui::Align2::LEFT_TOP
        } else if val >= max_dpi {
            egui::Align2::RIGHT_TOP
        } else {
            egui::Align2::CENTER_TOP
        };
        ui.painter().text(
            Pos2::new(tx, tick_rect.top() + 2.0),
            align,
            format!("{}", val),
            FontId::monospace(10.0),
            TEXT_MUTED,
        );
    }

    changed
}

fn read_first_font(fonts_dir: &std::path::Path, candidates: &[&str]) -> Option<Vec<u8>> {
    for name in candidates {
        if let Ok(bytes) = std::fs::read(fonts_dir.join(name)) {
            return Some(bytes);
        }
    }
    None
}

fn cached_font_definitions() -> &'static FontDefinitions {
    static FONTS: OnceLock<FontDefinitions> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut fonts = FontDefinitions::default();
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let fonts_dir = std::path::PathBuf::from(windir).join("Fonts");

        let has_prop = if let Some(bytes) = read_first_font(
            &fonts_dir,
            &["segoeui.ttf", "arial.ttf", "tahoma.ttf", "calibri.ttf"],
        ) {
            fonts
                .font_data
                .insert("win_prop".into(), Arc::new(FontData::from_owned(bytes)));
            true
        } else {
            false
        };

        let has_sb =
            if let Some(bytes) = read_first_font(&fonts_dir, &["seguisb.ttf", "arialbd.ttf"]) {
                fonts
                    .font_data
                    .insert("win_sb".into(), Arc::new(FontData::from_owned(bytes)));
                true
            } else {
                false
            };

        let has_mono = if let Some(bytes) =
            read_first_font(&fonts_dir, &["consola.ttf", "lucon.ttf", "cour.ttf"])
        {
            fonts
                .font_data
                .insert("win_mono".into(), Arc::new(FontData::from_owned(bytes)));
            true
        } else {
            false
        };

        if has_prop || has_mono {
            let mut prop = Vec::new();
            if has_prop {
                prop.push("win_prop".into());
            }
            if has_mono {
                prop.push("win_mono".into());
            }
            if let Some(existing) = fonts.families.get(&FontFamily::Proportional) {
                prop.extend(existing.iter().cloned());
            }
            fonts.families.insert(FontFamily::Proportional, prop);
        }

        let mut sb = Vec::new();
        if has_sb {
            sb.push("win_sb".into());
        }
        if has_prop {
            sb.push("win_prop".into());
        }
        if sb.is_empty() {
            if let Some(existing) = fonts.families.get(&FontFamily::Proportional) {
                sb = existing.clone();
            }
        }
        fonts
            .families
            .insert(FontFamily::Name("semibold".into()), sb);

        if has_mono || has_prop {
            let mut mono = Vec::new();
            if has_mono {
                mono.push("win_mono".into());
            }
            if has_prop {
                mono.push("win_prop".into());
            }
            if let Some(existing) = fonts.families.get(&FontFamily::Monospace) {
                mono.extend(existing.iter().cloned());
            }
            fonts.families.insert(FontFamily::Monospace, mono);
        }

        fonts
    })
}

pub fn configure_fonts_and_style(ctx: &egui::Context) {
    ctx.set_fonts(cached_font_definitions().clone());

    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_CANVAS;
    visuals.panel_fill = BG_CANVAS;
    visuals.extreme_bg_color = BG_RECESSED;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_SECONDARY);
    visuals.widgets.inactive.bg_fill = BG_CONTROL;
    visuals.widgets.inactive.weak_bg_fill = BG_CONTROL;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 38, 46);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, BORDER_STRONG);
    visuals.widgets.active.bg_fill = ACCENT_BLUE_DIM;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    visuals.selection.bg_fill = ACCENT_BLUE_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    ctx.set_visuals(visuals);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::{crc16_ccitt, DEFAULT_SECTOR_SIZE};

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

    #[test]
    fn test_apply_snapshot_force_sync_and_wired_tray_rate() {
        let mut ui = AppUiState::new();
        let prof1 = make_test_profile(1, 5, 3); // 4000 Hz wireless, 1000 Hz wired
        let mut snap = DeviceSnapshot::default_for_lang(Language::En);
        snap.connected = true;
        snap.is_wired = true;
        snap.active_profile_slot = 1;
        snap.directory = Some(ProfileDirectory {
            raw: vec![0xFF; DEFAULT_SECTOR_SIZE],
            enabled: [true, false, false, false, false],
        });
        snap.profiles = vec![prof1];

        ui.apply_snapshot(snap.clone());
        let tray_wired = ui.build_tray_state();
        assert_eq!(tray_wired.profiles[0].rate_hz, 1000);
        assert_eq!(tray_wired.active_rate_idx, 3);

        // Dirty draft is preserved on normal snapshot updates
        ui.draft_profiles[0].stages[0].dpi_x = 1600;
        assert!(ui.has_unsaved_changes());
        ui.apply_snapshot(snap.clone());
        assert_eq!(ui.draft_profiles[0].stages[0].dpi_x, 1600);

        // Explicit Refresh sets force_sync_next_snapshot and overwrites dirty draft
        ui.force_sync_next_snapshot = true;
        ui.apply_snapshot(snap);
        assert!(!ui.force_sync_next_snapshot);
        assert_eq!(ui.draft_profiles[0].stages[0].dpi_x, 800);
    }

    #[test]
    fn test_flush_pending_config_save_flag() {
        let mut ui = AppUiState::new();
        assert!(!ui.flush_pending_config_save());
        ui.config_dirty_since = Some(Instant::now());
        assert!(ui.flush_pending_config_save());
        assert!(!ui.flush_pending_config_save());
    }
}
